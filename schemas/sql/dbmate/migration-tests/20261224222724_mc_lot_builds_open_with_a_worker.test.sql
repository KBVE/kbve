-- An order is refused uncharged until a worker asks for builds, then runs to a
-- finished build or a refund; one racing a lot release never stays queued.

-- SEED
INSERT INTO auth.users (id) VALUES ('a5670000-0000-4000-8000-000000000001') ON CONFLICT DO NOTHING;
INSERT INTO mc.schematic (schematic_id, name, category, resource_path, dims_x, dims_y, dims_z, price_credits, price_khash)
VALUES ('build567_paid', 'Paid', 'house', 'schematics/build567.nbt', 8, 8, 8, 500, 40)
ON CONFLICT DO NOTHING;
INSERT INTO mc.lot (lot_id, world, chunk_x_range, chunk_z_range, anchor_y, owner_user_id, state)
VALUES ('build567_a', 'kbve:build567', '[0,1)', '[0,1)', 64, 'a5670000-0000-4000-8000-000000000001', 1)
ON CONFLICT DO NOTHING;
DO $$
DECLARE
    v_account UUID := wallet.ensure_user_account('a5670000-0000-4000-8000-000000000001');
BEGIN
    PERFORM wallet.service_credit(v_account, 'credits', 1000, 'admin', 'test', 'test', NULL, 'a5670000-0000-4000-8000-0000000000c1');
    PERFORM wallet.service_credit(v_account, 'khash', 100, 'admin', 'test', 'test', NULL, 'a5670000-0000-4000-8000-0000000000c2');
END;
$$;

-- ASSERT_AFTER_UP

-- From a refused order to a finished build and to a refund.
BEGIN;
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5670000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_key     UUID := gen_random_uuid();
    v_build   TEXT;
    v_wait    INTERVAL;
BEGIN
    PERFORM set_config('request.jwt.claims', format('{"role":"authenticated","sub":"%s"}', v_user), true);
    PERFORM mc.service_claim_pending_builds('w1', 0);
    IF public.proxy_lot_builds_open() THEN
        RAISE EXCEPTION 'fail: builds are open without a worker';
    END IF;

    FOREACH v_wait IN ARRAY ARRAY[NULL, interval '6 minutes'] LOOP
        IF v_wait IS NOT NULL THEN
            PERFORM mc.service_claim_pending_builds('w1', 1);
            UPDATE mc.lot_build_worker_seen SET seen_at = now() - v_wait;
        END IF;
        BEGIN
            PERFORM public.proxy_queue_build_on_lot('build567_a', 'build567_paid', v_key);
            RAISE EXCEPTION 'fail: a build was ordered that no server builds (%)', v_wait;
        EXCEPTION WHEN object_not_in_prerequisite_state THEN
            IF SQLERRM NOT LIKE 'lot builds are not open%' THEN RAISE; END IF;
        END;
        IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1000::bigint, 100::bigint)
           OR (SELECT state FROM mc.lot WHERE lot_id = 'build567_a') <> 1
           OR EXISTS (SELECT 1 FROM mc.lot_build_log WHERE lot_id = 'build567_a') THEN
            RAISE EXCEPTION 'fail: a refused order left something behind (%)', v_wait;
        END IF;
    END LOOP;

    PERFORM mc.service_claim_pending_builds('w1', 1);
    IF NOT public.proxy_lot_builds_open() THEN
        RAISE EXCEPTION 'fail: builds are closed while a worker asks for them';
    END IF;
    v_build := public.proxy_queue_build_on_lot('build567_a', 'build567_paid', v_key);
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (500::bigint, 60::bigint) THEN
        RAISE EXCEPTION 'fail: the order was not charged';
    END IF;

    -- The answer to a repeat does not depend on the worker.
    UPDATE mc.lot_build_worker_seen SET seen_at = now() - interval '1 hour';
    IF public.proxy_queue_build_on_lot('build567_a', 'build567_paid', v_key) <> v_build THEN
        RAISE EXCEPTION 'fail: a repeat of a paid order was not told its build';
    END IF;

    IF (SELECT c.build_id FROM mc.service_claim_pending_builds('w1', 1) c) <> v_build
       OR NOT mc.service_mark_build_applied(v_build, 'w1') THEN
        RAISE EXCEPTION 'fail: the build was not claimed and finished';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM mc.lot WHERE lot_id = 'build567_a' AND state = 2 AND current_schematic_id = 'build567_paid') THEN
        RAISE EXCEPTION 'fail: the order did not become a finished build';
    END IF;

    v_build := public.proxy_queue_build_on_lot('build567_a', 'build567_paid', gen_random_uuid());
    PERFORM mc.service_claim_pending_builds('w1', 1);
    IF NOT mc.service_mark_build_failed(v_build, 'w1', 'broken') THEN
        RAISE EXCEPTION 'fail: the failure was not taken';
    END IF;
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (500::bigint, 60::bigint)
       OR (SELECT state FROM mc.lot WHERE lot_id = 'build567_a') <> 2 THEN
        RAISE EXCEPTION 'fail: the failed build was not refunded';
    END IF;
END;
$$;
ROLLBACK;

CREATE EXTENSION IF NOT EXISTS dblink SCHEMA extensions;

-- An order and a release at the same moment, each one first.
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5670000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_conn    TEXT := format('host=127.0.0.1 port=5432 dbname=%s user=postgres password=postgres', current_database());
    v_order   TEXT;
    v_release TEXT;
    v_case    TEXT;
    v_err     TEXT;
    v_n       INTEGER;
BEGIN
    PERFORM extensions.dblink_connect('race_a', v_conn);
    PERFORM extensions.dblink_connect('race_b', v_conn);
    FOREACH v_case IN ARRAY ARRAY['order, forced release', 'order, plain release', 'release, order'] LOOP
        PERFORM extensions.dblink_exec('race_a', format($q$UPDATE mc.lot SET owner_user_id = %L, state = 1 WHERE lot_id = 'build567_a'$q$, v_user));
        PERFORM * FROM extensions.dblink('race_a', $q$SELECT count(*) FROM mc.service_claim_pending_builds('w1', 1)$q$) AS r(n BIGINT);
        v_order := format($q$SELECT mc.service_queue_build_on_lot('build567_a', 'build567_paid', %L, gen_random_uuid())$q$, v_user);
        v_release := format($q$SELECT count(*)::TEXT FROM mc.service_release_user_lots(%L, %L)$q$, v_user, v_case <> 'order, plain release');
        PERFORM extensions.dblink_exec('race_a', 'BEGIN');
        PERFORM * FROM extensions.dblink('race_a', CASE WHEN v_case = 'release, order' THEN v_release ELSE v_order END) AS r(x TEXT);
        PERFORM extensions.dblink_send_query('race_b', CASE WHEN v_case = 'release, order' THEN v_order ELSE v_release END);
        PERFORM pg_sleep(0.5);
        IF extensions.dblink_is_busy('race_b') = 0 THEN
            RAISE EXCEPTION 'fail: %: the second did not wait for the first', v_case;
        END IF;
        PERFORM extensions.dblink_exec('race_a', 'COMMIT');
        v_err := NULL;
        BEGIN
            PERFORM * FROM extensions.dblink_get_result('race_b') AS r(x TEXT);
        EXCEPTION WHEN OTHERS THEN
            v_err := SQLERRM;
        END;
        PERFORM * FROM extensions.dblink_get_result('race_b', false) AS r(x TEXT);

        SELECT count(*) INTO v_n
          FROM mc.lot_build_log b JOIN mc.lot l USING (lot_id)
         WHERE b.lot_id = 'build567_a' AND b.apply_state IN (0, 3) AND l.owner_user_id IS NULL;
        IF v_n <> 0 THEN
            RAISE EXCEPTION 'fail: %: a build is queued on a lot without an owner', v_case;
        END IF;
        IF v_case = 'order, plain release' THEN
            IF v_err IS NULL OR v_err NOT LIKE '%has active build jobs%' THEN
                RAISE EXCEPTION 'fail: %: the release went through (%)', v_case, v_err;
            END IF;
            PERFORM * FROM extensions.dblink('race_a', format(
                $q$SELECT count(*) FROM mc.service_release_user_lots(%L, true)$q$, v_user)) AS r(n BIGINT);
        ELSIF v_case = 'release, order' THEN
            IF v_err IS NULL OR v_err NOT LIKE '%does not own lot%' THEN
                RAISE EXCEPTION 'fail: %: the order went through (%)', v_case, v_err;
            END IF;
        ELSIF v_err IS NOT NULL THEN
            RAISE EXCEPTION 'fail: %: %', v_case, v_err;
        END IF;
        IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1000::bigint, 100::bigint) THEN
            RAISE EXCEPTION 'fail: %: the price did not come back once', v_case;
        END IF;
    END LOOP;
    PERFORM extensions.dblink_disconnect('race_a');
    PERFORM extensions.dblink_disconnect('race_b');
END;
$$;
DROP EXTENSION dblink;

DELETE FROM mc.lot_build_worker_seen;
DO $$
BEGIN
    IF has_function_privilege('anon', 'public.proxy_lot_builds_open()', 'EXECUTE')
       OR has_function_privilege('authenticated', 'public.proxy_lot_builds_open()', 'EXECUTE')
       OR has_table_privilege('service_role', 'mc.lot_build_worker_seen', 'SELECT, INSERT, UPDATE, DELETE') THEN
        RAISE EXCEPTION 'fail: open to a role that must not have it';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
BEGIN;
UPDATE mc.lot SET owner_user_id = 'a5670000-0000-4000-8000-000000000001', state = 1 WHERE lot_id = 'build567_a';
SELECT mc.service_queue_build_on_lot('build567_a', 'build567_paid', 'a5670000-0000-4000-8000-000000000001', gen_random_uuid());
SELECT * FROM mc.service_claim_pending_builds('w1', 1);
SELECT * FROM mc.service_release_user_lots('a5670000-0000-4000-8000-000000000001', true);
DO $$
BEGIN
    IF to_regclass('mc.lot_build_worker_seen') IS NOT NULL
       OR to_regprocedure('mc.lot_builds_open()') IS NOT NULL
       OR to_regprocedure('public.proxy_lot_builds_open()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: something of the migration is left';
    END IF;
END;
$$;
ROLLBACK;
DELETE FROM mc.lot WHERE lot_id LIKE 'build567_%';
DELETE FROM mc.schematic WHERE schematic_id LIKE 'build567_%';
