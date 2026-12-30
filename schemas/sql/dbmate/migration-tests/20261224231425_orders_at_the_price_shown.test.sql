-- A lot purchase and a vanity renewal are charged at the price the person saw,
-- or refused with the price as it is and nothing charged.

-- SEED
INSERT INTO auth.users (id) VALUES ('a5810000-0000-4000-8000-000000000001')
ON CONFLICT DO NOTHING;
INSERT INTO mc.lot (lot_id, world, chunk_x_range, chunk_z_range, anchor_y, price_credits, price_khash)
VALUES ('price581_paid', 'kbve:price581', '[0,1)', '[0,1)', 64, 500, 40),
       ('price581_free', 'kbve:price581', '[1,2)', '[0,1)', 64, 0, 0)
ON CONFLICT DO NOTHING;

-- ASSERT_AFTER_UP

BEGIN;
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5810000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_key     UUID := gen_random_uuid();
    v_id      TEXT;
    v_detail  TEXT;
    v_seen    BIGINT[];
BEGIN
    PERFORM wallet.service_credit(v_account, 'credits', 1000, 'admin', 'test', 'test', NULL, gen_random_uuid());
    PERFORM wallet.service_credit(v_account, 'khash', 100, 'admin', 'test', 'test', NULL, gen_random_uuid());
    PERFORM set_config('request.jwt.claims', format('{"role":"authenticated","sub":"%s"}', v_user), true);

    -- Drawn at 500 + 40, then changed: dearer than the balance, cheaper, and moved between the currencies.
    FOREACH v_seen SLICE 1 IN ARRAY ARRAY[[5000, 40], [300, 40], [500, 90], [540, 0]]::BIGINT[] LOOP
        UPDATE mc.lot SET price_credits = v_seen[1], price_khash = v_seen[2] WHERE lot_id = 'price581_paid';
        BEGIN
            PERFORM public.proxy_purchase_lot('price581_paid', v_key, 500, 40);
            RAISE EXCEPTION 'fail: charged at %, not at the price shown', v_seen;
        EXCEPTION WHEN invalid_parameter_value THEN
            GET STACKED DIAGNOSTICS v_detail = PG_EXCEPTION_DETAIL;
            IF v_detail::jsonb IS DISTINCT FROM jsonb_build_object('price_credits', v_seen[1], 'price_khash', v_seen[2]) THEN
                RAISE EXCEPTION 'fail: the refusal does not name the price: %', v_detail;
            END IF;
        END;
    END LOOP;
    UPDATE mc.lot SET price_credits = 600, price_khash = 40 WHERE lot_id = 'price581_paid';

    -- A client that sends no price, or half of one, and a free lot that is not said to be free.
    BEGIN
        PERFORM public.proxy_purchase_lot('price581_paid', v_key);
        RAISE EXCEPTION 'fail: charged without a price';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;
    BEGIN
        PERFORM public.proxy_purchase_lot('price581_paid', v_key, 600);
        RAISE EXCEPTION 'fail: charged at half a price';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;
    BEGIN
        PERFORM public.proxy_purchase_lot('price581_free', v_key);
        RAISE EXCEPTION 'fail: a free lot was sold without a price';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1000::bigint, 100::bigint)
       OR EXISTS (SELECT 1 FROM mc.lot WHERE lot_id LIKE 'price581_%' AND state <> 0)
       OR EXISTS (SELECT 1 FROM mc.lot_purchase WHERE buyer_user_id = v_user) THEN
        RAISE EXCEPTION 'fail: a refused purchase left something';
    END IF;

    -- At the answered price it is sold, and its key answers whatever the price is by then.
    v_id := public.proxy_purchase_lot('price581_paid', v_key, 600, 40);
    UPDATE mc.lot SET price_credits = 700 WHERE lot_id = 'price581_paid';
    IF public.proxy_purchase_lot('price581_paid', v_key, 600, 40) <> v_id
       OR public.proxy_purchase_lot('price581_paid', v_key) <> v_id THEN
        RAISE EXCEPTION 'fail: a repeated key is not the same purchase';
    END IF;
    PERFORM public.proxy_purchase_lot('price581_free', gen_random_uuid(), 0, 0);
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (400::bigint, 60::bigint) THEN
        RAISE EXCEPTION 'fail: the charge is not the price shown';
    END IF;
END;
$$;
ROLLBACK;

BEGIN;
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5810000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_key     UUID := gen_random_uuid();
    v_until   TIMESTAMPTZ;
    r         RECORD;
BEGIN
    PERFORM wallet.service_credit(v_account, 'credits', 5000, 'admin', 'test', 'test', NULL, gen_random_uuid());
    SELECT * INTO r FROM discordsh.service_vanity_claim(v_user, 'zq');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: claim: %', r; END IF;
    v_until := r.paid_until;

    -- Drawn at 1,000 a month, then the rent goes up past the balance.
    CREATE OR REPLACE FUNCTION discordsh.vanity_rent(p_name TEXT) RETURNS BIGINT
        LANGUAGE sql IMMUTABLE SET search_path = '' AS 'SELECT 3000::BIGINT';
    SELECT * INTO r FROM discordsh.service_vanity_renew(v_user, 'zq', 2, v_key, 2000, 'credits');
    IF r.success OR r.price_changed IS DISTINCT FROM '{"rent": 3000, "total": 6000, "currency": "credits"}'::jsonb THEN
        RAISE EXCEPTION 'fail: raised rent: %', r;
    END IF;

    CREATE OR REPLACE FUNCTION discordsh.vanity_rent(p_name TEXT) RETURNS BIGINT
        LANGUAGE sql IMMUTABLE SET search_path = '' AS 'SELECT 700::BIGINT';
    FOR r IN
        SELECT a.* FROM (VALUES (2000::BIGINT, 'credits'), (1400, 'khash'), (1400, NULL), (NULL, 'credits'), (NULL, NULL)) s(total, currency),
            LATERAL discordsh.service_vanity_renew(v_user, 'zq', 2, v_key, s.total, s.currency) a
    LOOP
        IF r.success OR r.price_changed IS DISTINCT FROM '{"rent": 700, "total": 1400, "currency": "credits"}'::jsonb THEN
            RAISE EXCEPTION 'fail: another price or none: %', r;
        END IF;
    END LOOP;
    -- As a service that predates the price calls it.
    SELECT * INTO r FROM discordsh.service_vanity_renew(p_user_id => v_user, p_name => 'zq', p_months => 2, p_idempotency_key => v_key);
    IF r.success OR r.message NOT LIKE '%nothing was charged%1400 credits%' THEN
        RAISE EXCEPTION 'fail: an old service: %', r;
    END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_account) <> 4000
       OR (SELECT paid_until FROM discordsh.vanities WHERE name = 'zq') <> v_until THEN
        RAISE EXCEPTION 'fail: a refused renewal left something';
    END IF;

    SELECT * INTO r FROM discordsh.service_vanity_renew(v_user, 'zq', 2, v_key, 1400, 'credits');
    IF NOT r.success OR r.price_changed IS NOT NULL OR r.paid_until <> v_until + INTERVAL '60 days' THEN
        RAISE EXCEPTION 'fail: renewal at the answered price: %', r;
    END IF;
    v_until := r.paid_until;

    -- Its key answers with it after another change, for the same months only.
    CREATE OR REPLACE FUNCTION discordsh.vanity_rent(p_name TEXT) RETURNS BIGINT
        LANGUAGE sql IMMUTABLE SET search_path = '' AS 'SELECT 0::BIGINT';
    SELECT * INTO r FROM discordsh.service_vanity_renew(v_user, 'zq', 2, v_key, 1400, 'credits');
    IF NOT r.success OR r.paid_until <> v_until THEN RAISE EXCEPTION 'fail: repeated key: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_renew(v_user, 'zq', 1, v_key, 1400, 'credits');
    IF r.success OR r.message NOT LIKE '%already used%' THEN RAISE EXCEPTION 'fail: a spent key renewed another term: %', r; END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_account) <> 2600 THEN
        RAISE EXCEPTION 'fail: the charge is not the price shown';
    END IF;
END;
$$;
ROLLBACK;

-- With 20261224222724: a lot bought at its price takes a build only while a worker
-- asks for one, and a refusal at an old price after its release charges nothing.
BEGIN;
INSERT INTO mc.schematic (schematic_id, name, category, resource_path, dims_x, dims_y, dims_z, price_credits, price_khash)
VALUES ('price581_house', 'House', 'house', 'schematics/price581.nbt', 8, 8, 8, 100, 10);
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5810000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_key     UUID := gen_random_uuid();
    v_build   TEXT;
BEGIN
    PERFORM wallet.service_credit(v_account, 'credits', 2000, 'admin', 'test', 'test', NULL, gen_random_uuid());
    PERFORM wallet.service_credit(v_account, 'khash', 200, 'admin', 'test', 'test', NULL, gen_random_uuid());
    PERFORM set_config('request.jwt.claims', format('{"role":"authenticated","sub":"%s"}', v_user), true);
    DELETE FROM mc.lot_build_worker_seen;

    PERFORM public.proxy_purchase_lot('price581_paid', gen_random_uuid(), 500, 40);
    BEGIN
        PERFORM public.proxy_queue_build_on_lot('price581_paid', 'price581_house', v_key);
        RAISE EXCEPTION 'fail: a build was ordered that no server builds';
    EXCEPTION WHEN object_not_in_prerequisite_state THEN
        IF SQLERRM NOT LIKE 'lot builds are not open%' THEN RAISE; END IF;
    END;
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1500::bigint, 160::bigint) THEN
        RAISE EXCEPTION 'fail: the refused build was charged, or the lot was not';
    END IF;

    PERFORM mc.service_claim_pending_builds('w581', 1);
    v_build := public.proxy_queue_build_on_lot('price581_paid', 'price581_house', v_key);
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1400::bigint, 150::bigint) THEN
        RAISE EXCEPTION 'fail: the build was not charged';
    END IF;
    PERFORM * FROM mc.service_release_user_lots(v_user, true);
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1500::bigint, 160::bigint)
       OR (SELECT apply_state FROM mc.lot_build_log WHERE build_id = v_build) <> 4 THEN
        RAISE EXCEPTION 'fail: the released build was not cancelled and refunded';
    END IF;

    UPDATE mc.lot SET price_credits = 600 WHERE lot_id = 'price581_paid';
    BEGIN
        PERFORM public.proxy_purchase_lot('price581_paid', gen_random_uuid(), 500, 40);
        RAISE EXCEPTION 'fail: the released lot was sold at its old price';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1500::bigint, 160::bigint) THEN
        RAISE EXCEPTION 'fail: a refused purchase of the released lot was charged';
    END IF;
END;
$$;
ROLLBACK;

-- Only the server calls them.
DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'public.proxy_purchase_lot(text, uuid, bigint, bigint)',
        'mc.proxy_purchase_lot(text, uuid, bigint, bigint)',
        'mc.service_purchase_lot(text, uuid, uuid, bigint, bigint)',
        'discordsh.service_vanity_renew(uuid, text, integer, uuid, bigint, text)'
    ] LOOP
        IF has_function_privilege('anon', f, 'EXECUTE') OR has_function_privilege('authenticated', f, 'EXECUTE')
           OR NOT has_function_privilege('service_role', f, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: wrong callers of %', f;
        END IF;
    END LOOP;
    IF (SELECT count(*) FROM pg_proc WHERE proname IN ('proxy_purchase_lot', 'service_purchase_lot', 'service_vanity_renew')) <> 4 THEN
        RAISE EXCEPTION 'fail: an overload is left';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'public.proxy_purchase_lot(text, uuid)',
        'mc.proxy_purchase_lot(text, uuid)',
        'mc.service_purchase_lot(text, uuid, uuid)',
        'discordsh.service_vanity_renew(uuid, text, integer, uuid)'
    ] LOOP
        IF has_function_privilege('anon', f, 'EXECUTE') OR has_function_privilege('authenticated', f, 'EXECUTE')
           OR NOT has_function_privilege('service_role', f, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: wrong callers of % after down', f;
        END IF;
    END LOOP;
    IF to_regprocedure('mc._refuse_other_price(text, bigint, bigint, bigint, bigint)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: something of the migration is left';
    END IF;
    IF to_regprocedure('public.proxy_lot_builds_open()') IS NULL
       OR pg_get_functiondef('mc.service_queue_build_on_lot(text, text, uuid, uuid)'::regprocedure) NOT LIKE '%lot_builds_open%' THEN
        RAISE EXCEPTION 'fail: undoing it undid 20261224222724';
    END IF;
END;
$$;
DELETE FROM mc.lot WHERE lot_id LIKE 'price581_%';
