-- A withdraw can be cancelled or run out, its item comes back, and a late
-- receipt settles nothing.

-- SEED
INSERT INTO auth.users (id) VALUES
    ('a1360000-0000-4000-8000-000000000110'),
    ('a1360000-0000-4000-8000-000000000111')
ON CONFLICT DO NOTHING;

SELECT inventory.service_register_bridge_secret(
    'withdraw_expiry_test', 'this-is-a-test-secret-that-is-long-enough-32', 'withdraw expiry test');

CREATE OR REPLACE FUNCTION public.__wd_account(p_n TEXT) RETURNS UUID LANGUAGE sql AS $$
    SELECT id FROM wallet.account WHERE kind = 'user'
       AND user_id = ('a1360000-0000-4000-8000-0000000001' || p_n)::uuid
$$;
CREATE OR REPLACE FUNCTION public.__wd_item(p_ref TEXT, p_qty BIGINT, p_nbt JSONB DEFAULT '{}') RETURNS UUID LANGUAGE sql AS $$
    INSERT INTO inventory.item (owner_account, kind, ref, qty, nbt, source)
    VALUES (public.__wd_account('10'), 'mc_item', p_ref || '_' || gen_random_uuid(), p_qty, p_nbt, 'test')
    RETURNING id
$$;
CREATE OR REPLACE FUNCTION public.__wd_begin(p_item UUID, p_qty BIGINT) RETURNS BIGINT LANGUAGE sql AS $$
    SELECT inventory.service_withdraw_begin(public.__wd_account('10'), p_item, p_qty,
        'withdraw_expiry_test', '{}'::jsonb, gen_random_uuid())
$$;
CREATE OR REPLACE FUNCTION public.__wd_age(p_req BIGINT) RETURNS VOID LANGUAGE sql AS $$
    UPDATE inventory.bridge_request
       SET created_at = now() - interval '1 hour', expires_at = now() - interval '1 minute'
     WHERE id = p_req
$$;
CREATE OR REPLACE FUNCTION public.__wd_settle(p_req BIGINT) RETURNS VOID LANGUAGE plpgsql AS $$
DECLARE
    v_secret  TEXT := 'this-is-a-test-secret-that-is-long-enough-32';
    v_payload TEXT := 'withdraw:' || p_req;
BEGIN
    PERFORM inventory.service_withdraw_settle(p_req,
        encode(extensions.digest(v_payload || gen_random_uuid(), 'sha256'), 'hex'),
        v_secret,
        encode(extensions.hmac(v_payload::bytea, v_secret::bytea, 'sha256'), 'hex'),
        encode(extensions.digest(v_payload, 'sha256'), 'hex'),
        v_payload);
END;
$$;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    v_item UUID;
    v_part UUID;
    v_req  BIGINT;
BEGIN
    -- A part taken from a stack goes back onto it, once.
    v_item := public.__wd_item('split', 10);
    v_req := public.__wd_begin(v_item, 4);
    SELECT item_id INTO v_part FROM inventory.bridge_request WHERE id = v_req;
    BEGIN
        PERFORM inventory.service_withdraw_cancel(public.__wd_account('11'), v_req);
        RAISE EXCEPTION 'fail: another account cancelled the withdraw';
    EXCEPTION WHEN SQLSTATE 'INV01' THEN NULL;
    END;
    IF NOT inventory.service_withdraw_cancel(public.__wd_account('10'), v_req)
       OR inventory.service_withdraw_cancel(public.__wd_account('10'), v_req) THEN
        RAISE EXCEPTION 'fail: cancel is not true once and false after';
    END IF;
    IF (SELECT qty FROM inventory.item WHERE id = v_item) <> 10
       OR (SELECT state FROM inventory.item WHERE id = v_part) <> 'consumed' THEN
        RAISE EXCEPTION 'fail: the cancelled part did not go back onto its stack';
    END IF;
    BEGIN
        PERFORM public.__wd_settle(v_req);
        RAISE EXCEPTION 'fail: a receipt settled a cancelled withdraw';
    EXCEPTION WHEN SQLSTATE 'INV04' THEN NULL;
    END;

    -- An item withdrawn whole is held again.
    v_item := public.__wd_item('whole', 1, '{"id":"sword"}');
    v_req := public.__wd_begin(v_item, 1);
    PERFORM inventory.service_withdraw_cancel(public.__wd_account('10'), v_req);
    IF (SELECT state FROM inventory.item WHERE id = v_item) <> 'held' THEN
        RAISE EXCEPTION 'fail: the whole item is not held again';
    END IF;

    -- A receipt in time settles, and a settled withdraw cannot be cancelled.
    v_req := public.__wd_begin(v_item, 1);
    PERFORM public.__wd_settle(v_req);
    BEGIN
        PERFORM inventory.service_withdraw_cancel(public.__wd_account('10'), v_req);
        RAISE EXCEPTION 'fail: a settled withdraw was cancelled';
    EXCEPTION WHEN SQLSTATE 'INV04' THEN NULL;
    END;
END;
$$;

DO $$
DECLARE
    v_bad      UUID := public.__wd_item('bad', 1, '{"id":"bad"}');
    v_good     UUID := public.__wd_item('good', 1, '{"id":"good"}');
    v_live     UUID := public.__wd_item('live', 1, '{"id":"live"}');
    v_bad_req  BIGINT := public.__wd_begin(v_bad, 1);
    v_good_req BIGINT := public.__wd_begin(v_good, 1);
    v_live_req BIGINT := public.__wd_begin(v_live, 1);
    v_dep_req  BIGINT;
    v_run      RECORD;
BEGIN
    v_dep_req := inventory.service_deposit_begin(public.__wd_account('10'), 'mc_item', 'late', 1,
        '{}'::jsonb, 'withdraw_expiry_test', '{}'::jsonb, gen_random_uuid());
    PERFORM public.__wd_age(v_bad_req), public.__wd_age(v_good_req), public.__wd_age(v_dep_req);
    UPDATE inventory.item SET state = 'consumed' WHERE id = v_bad;

    BEGIN
        PERFORM public.__wd_settle(v_good_req);
        RAISE EXCEPTION 'fail: a late receipt settled';
    EXCEPTION WHEN SQLSTATE 'INV05' THEN NULL;
    END;

    SELECT * INTO v_run FROM inventory.service_expire_bridge_requests(1000);
    IF v_run.expired < 2 OR v_run.skipped <> 1 THEN
        RAISE EXCEPTION 'fail: the sweep reported %', v_run;
    END IF;
    IF (SELECT state FROM inventory.item WHERE id = v_good) <> 'held'
       OR (SELECT (status, terminal_reason) IS DISTINCT FROM ('cancelled'::inventory.bridge_status, 'expired'::text)
             FROM inventory.bridge_request WHERE id = v_good_req)
       OR (SELECT status FROM inventory.bridge_request WHERE id = v_dep_req) <> 'cancelled' THEN
        RAISE EXCEPTION 'fail: the expired requests were not closed';
    END IF;
    IF (SELECT status FROM inventory.bridge_request WHERE id = v_bad_req) <> 'pending'
       OR (SELECT state FROM inventory.item WHERE id = v_live) <> 'transit_out'
       OR (SELECT status FROM inventory.bridge_request WHERE id = v_live_req) <> 'pending' THEN
        RAISE EXCEPTION 'fail: the sweep touched a request it should have left';
    END IF;
    -- Leave no request that would fail a later run.
    UPDATE inventory.bridge_request
       SET status = 'failed', completed_at = now(), terminal_reason = 'test' WHERE id = v_bad_req;

    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron')
       AND NOT EXISTS (SELECT 1 FROM cron.job WHERE jobname = 'inventory-expire-bridge-requests') THEN
        RAISE EXCEPTION 'fail: the sweep is not scheduled';
    END IF;
END;
$$;

DO $$
DECLARE
    v_fn TEXT;
BEGIN
    FOREACH v_fn IN ARRAY ARRAY[
        'inventory.withdraw_return(inventory.bridge_request, text)',
        'inventory.service_withdraw_cancel(uuid, bigint)',
        'inventory.service_expire_bridge_requests(integer)',
        'inventory.service_withdraw_settle(bigint, text, text, text, text, text)'] LOOP
        IF has_function_privilege('anon', v_fn, 'EXECUTE')
           OR has_function_privilege('authenticated', v_fn, 'EXECUTE')
           OR NOT has_function_privilege('service_role', v_fn, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: grants on %', v_fn;
        END IF;
    END LOOP;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    v_item UUID := public.__wd_item('down', 1, '{"id":"down"}');
    v_req  BIGINT := public.__wd_begin(v_item, 1);
BEGIN
    IF to_regprocedure('inventory.service_withdraw_cancel(uuid, bigint)') IS NOT NULL
       OR to_regprocedure('inventory.service_expire_bridge_requests(integer)') IS NOT NULL
       OR EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'withdraw_return') THEN
        RAISE EXCEPTION 'fail: the new functions outlived the down';
    END IF;
    PERFORM public.__wd_age(v_req);
    PERFORM public.__wd_settle(v_req);
END;
$$;
DROP FUNCTION public.__wd_settle(BIGINT), public.__wd_age(BIGINT), public.__wd_begin(UUID, BIGINT),
              public.__wd_item(TEXT, BIGINT, JSONB), public.__wd_account(TEXT);
