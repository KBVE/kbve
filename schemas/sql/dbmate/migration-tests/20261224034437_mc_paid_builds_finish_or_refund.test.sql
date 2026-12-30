-- An order runs through to a finished build; one that cannot finish is tried
-- again or refunded once, never both; no mc function is ambiguous any more.

-- SEED
INSERT INTO auth.users (id) VALUES
    ('a5500000-0000-4000-8000-000000000001'),
    ('a5500000-0000-4000-8000-000000000002')
ON CONFLICT DO NOTHING;
INSERT INTO mc.schematic (schematic_id, name, category, resource_path, dims_x, dims_y, dims_z, price_credits, price_khash)
VALUES ('build550_paid', 'Paid', 'house', 'schematics/build550.nbt', 8, 8, 8, 500, 40),
       ('build550_free', 'Free', 'house', 'schematics/build550.nbt', 8, 8, 8, 0, 0)
ON CONFLICT DO NOTHING;
INSERT INTO mc.lot (lot_id, world, chunk_x_range, chunk_z_range, anchor_y, owner_user_id, state)
VALUES ('build550_a', 'kbve:build550', '[0,1)', '[0,1)', 64, 'a5500000-0000-4000-8000-000000000001', 1),
       ('build550_b', 'kbve:build550', '[1,2)', '[0,1)', 64, 'a5500000-0000-4000-8000-000000000001', 1)
ON CONFLICT DO NOTHING;
DO $$
DECLARE
    v_account UUID := wallet.ensure_user_account('a5500000-0000-4000-8000-000000000001');
BEGIN
    PERFORM wallet.service_credit(v_account, 'credits', 1000, 'admin', 'test', 'test', NULL, 'a5500000-0000-4000-8000-0000000000c1');
    PERFORM wallet.service_credit(v_account, 'khash', 100, 'admin', 'test', 'test', NULL, 'a5500000-0000-4000-8000-0000000000c2');
END;
$$;

-- ASSERT_AFTER_UP

-- An order is paid, claimed with all a worker needs, built, and demolished.
BEGIN;
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5500000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_build   TEXT;
    v_job     RECORD;
    v_n       INTEGER;
BEGIN
    v_build := mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, gen_random_uuid());
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (500::bigint, 60::bigint) THEN
        RAISE EXCEPTION 'fail: the order was not charged';
    END IF;
    IF (SELECT count(*) FROM mc.service_claim_pending_builds('w1', 0)) <> 0 THEN
        RAISE EXCEPTION 'fail: a claim of nothing claimed something';
    END IF;

    PERFORM set_config('request.jwt.claims', '{"role":"service_role"}', true);
    SELECT * INTO STRICT v_job FROM public.proxy_service_claim_pending_builds('w1', 10);
    IF v_job.build_id <> v_build OR v_job.lot_id <> 'build550_a' OR v_job.actor_user_id <> v_user
       OR v_job.resource_path <> 'schematics/build550.nbt' OR v_job.dims_x <> 8 OR v_job.block_x_max <> 15 THEN
        RAISE EXCEPTION 'fail: wrong job claimed: %', v_job;
    END IF;
    SELECT count(*) INTO v_n FROM mc.service_claim_pending_builds('w2', 10);
    IF v_n <> 0 THEN
        RAISE EXCEPTION 'fail: a claimed job was claimed again';
    END IF;
    IF mc.service_mark_build_applied(v_build, 'w2') THEN
        RAISE EXCEPTION 'fail: another worker finished the job';
    END IF;
    IF NOT public.proxy_service_mark_build_applied(v_build, 'w1') THEN
        RAISE EXCEPTION 'fail: the build was not finished';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM mc.lot WHERE lot_id = 'build550_a' AND state = 2 AND current_schematic_id = 'build550_paid')
       OR NOT EXISTS (SELECT 1 FROM mc.lot_build_log WHERE build_id = v_build AND apply_state = 1 AND applied_at IS NOT NULL AND refunded_at IS NULL) THEN
        RAISE EXCEPTION 'fail: the lot does not carry the finished build';
    END IF;
    IF mc.service_mark_build_failed(v_build, 'w1', 'late') THEN
        RAISE EXCEPTION 'fail: a finished build was failed';
    END IF;
END;
$$;
ROLLBACK;

-- A finished build is never refunded, and one still running neither.
BEGIN;
DO $$
DECLARE
    v_user  CONSTANT UUID := 'a5500000-0000-4000-8000-000000000001';
    v_build TEXT;
    v_state SMALLINT;
BEGIN
    v_build := mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, gen_random_uuid());
    FOREACH v_state IN ARRAY ARRAY[0, 3, 1]::SMALLINT[] LOOP
        IF v_state = 3 THEN
            PERFORM mc.service_claim_pending_builds('w1', 10);
        ELSIF v_state = 1 THEN
            PERFORM mc.service_mark_build_applied(v_build, 'w1');
        END IF;
        IF (SELECT apply_state FROM mc.lot_build_log WHERE build_id = v_build) <> v_state THEN
            RAISE EXCEPTION 'fail: expected state %', v_state;
        END IF;
        BEGIN
            PERFORM mc._refund_build(v_build);
            RAISE EXCEPTION 'fail: a build in state % was refunded', v_state;
        EXCEPTION WHEN invalid_parameter_value THEN NULL;
        END;
    END LOOP;
    PERFORM mc.service_queue_demolish_lot('build550_a', v_user, gen_random_uuid());
    SELECT c.build_id INTO STRICT v_build FROM mc.service_claim_pending_builds('w1', 10) c WHERE c.resource_path IS NULL;
    PERFORM mc.service_mark_build_applied(v_build, 'w1');
    IF NOT EXISTS (SELECT 1 FROM mc.lot WHERE lot_id = 'build550_a' AND state = 1 AND current_schematic_id IS NULL) THEN
        RAISE EXCEPTION 'fail: the demolition did not finish';
    END IF;
END;
$$;
ROLLBACK;

-- A build its worker reports as failed is refunded once, told to the player and never retried.
BEGIN;
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5500000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_key     UUID := gen_random_uuid();
    v_build   TEXT;
    v_mine    RECORD;
BEGIN
    v_build := mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, v_key);
    PERFORM mc.service_claim_pending_builds('w1', 10);
    IF NOT mc.service_mark_build_failed(v_build, 'w1', 'secret worker text') THEN
        RAISE EXCEPTION 'fail: the failure was not taken';
    END IF;
    IF mc.service_mark_build_failed(v_build, 'w1', 'again') OR mc._refund_build(v_build) THEN
        RAISE EXCEPTION 'fail: a second failure was taken';
    END IF;
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1000::bigint, 100::bigint) THEN
        RAISE EXCEPTION 'fail: the price did not come back once';
    END IF;
    IF (SELECT count(*) FROM wallet.ledger WHERE account_id = v_account AND source_kind = 'refund') <> 2 THEN
        RAISE EXCEPTION 'fail: expected one refund for each currency';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM mc.lot WHERE lot_id = 'build550_a' AND state = 1 AND current_schematic_id IS NULL) THEN
        RAISE EXCEPTION 'fail: the lot is still under build';
    END IF;

    BEGIN
        PERFORM mc.service_retry_failed_build(v_build, true);
        RAISE EXCEPTION 'fail: a refunded build was retried';
    EXCEPTION WHEN invalid_parameter_value THEN
        IF SQLERRM NOT LIKE '%was refunded%' THEN RAISE; END IF;
    END;
    BEGIN
        UPDATE mc.lot_build_log SET apply_state = 0, failed_at = NULL WHERE build_id = v_build;
        RAISE EXCEPTION 'fail: a refunded build was queued by hand';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        UPDATE mc.lot_build_log SET refunded_at = NULL WHERE build_id = v_build;
        RAISE EXCEPTION 'fail: a refund lost its time but kept its ledger rows';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    IF mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, v_key) <> v_build
       OR (SELECT credits FROM wallet.balance WHERE account_id = v_account) <> 1000 THEN
        RAISE EXCEPTION 'fail: a repeat of the failed order was charged';
    END IF;

    PERFORM set_config('request.jwt.claims', format('{"role":"authenticated","sub":"%s"}', v_user), true);
    SELECT * INTO STRICT v_mine FROM public.proxy_list_my_builds();
    IF v_mine.build_id <> v_build OR v_mine.apply_state <> 2 OR v_mine.refunded_at IS NULL
       OR v_mine.price_credits <> 500 OR v_mine.price_khash <> 40 OR row_to_json(v_mine)::text LIKE '%secret%' THEN
        RAISE EXCEPTION 'fail: the player is not told right: %', v_mine;
    END IF;
    PERFORM set_config('request.jwt.claims', '{"role":"authenticated","sub":"a5500000-0000-4000-8000-000000000002"}', true);
    IF EXISTS (SELECT 1 FROM public.proxy_list_my_builds()) THEN
        RAISE EXCEPTION 'fail: another player sees the build';
    END IF;
    PERFORM set_config('request.jwt.claims', '', true);
    BEGIN
        PERFORM public.proxy_list_my_builds();
        RAISE EXCEPTION 'fail: an anonymous caller was answered';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;

    IF mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, gen_random_uuid()) = v_build THEN
        RAISE EXCEPTION 'fail: the lot cannot be ordered again';
    END IF;
END;
$$;
ROLLBACK;

-- A silent worker's build is tried again without a refund, five claims in all, then refunded once.
BEGIN;
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5500000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_paid    TEXT;
    v_free    TEXT;
    v_swept   RECORD;
BEGIN
    v_paid := mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, gen_random_uuid());
    v_free := mc.service_queue_build_on_lot('build550_b', 'build550_free', v_user, gen_random_uuid());
    FOR i IN 1..5 LOOP
        IF (SELECT count(*) FROM mc.service_claim_pending_builds('w' || i, 10)) <> 2 THEN
            RAISE EXCEPTION 'fail: claim % did not get both builds', i;
        END IF;
        SELECT * INTO STRICT v_swept FROM mc.service_requeue_stale_claims(600, 128);
        IF (v_swept.requeued_count, v_swept.exhausted_count) <> (0, 0) THEN
            RAISE EXCEPTION 'fail: a fresh claim was swept';
        END IF;
        UPDATE mc.lot_build_log SET claimed_at = now() - interval '11 minutes' WHERE build_id IN (v_paid, v_free);
        SELECT * INTO STRICT v_swept FROM mc.service_requeue_stale_claims(600, 128);
        IF i < 5 THEN
            IF (v_swept.requeued_count, v_swept.exhausted_count) <> (2, 0)
               OR EXISTS (SELECT 1 FROM wallet.ledger WHERE account_id = v_account AND source_kind = 'refund') THEN
                RAISE EXCEPTION 'fail: attempt % was not simply tried again', i;
            END IF;
        ELSIF (v_swept.requeued_count, v_swept.exhausted_count) <> (0, 2) THEN
            RAISE EXCEPTION 'fail: the last attempt did not end the builds: %', v_swept;
        END IF;
    END LOOP;
    IF (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1000::bigint, 100::bigint) THEN
        RAISE EXCEPTION 'fail: the exhausted build was not refunded once';
    END IF;
    IF EXISTS (SELECT 1 FROM mc.lot WHERE lot_id LIKE 'build550_%' AND state <> 1)
       OR EXISTS (SELECT 1 FROM mc.service_claim_pending_builds('w6', 10)) THEN
        RAISE EXCEPTION 'fail: an exhausted build is still in the way';
    END IF;
    IF mc.service_mark_build_applied(v_paid, 'w5') THEN
        RAISE EXCEPTION 'fail: a refunded build was finished by its late worker';
    END IF;

    -- A free one can be retried, but not into a queue that never picks it up.
    BEGIN
        PERFORM mc.service_retry_failed_build(v_free);
        RAISE EXCEPTION 'fail: a build without attempts left was queued';
    EXCEPTION WHEN invalid_parameter_value THEN
        IF SQLERRM NOT LIKE '%used its attempts%' THEN RAISE; END IF;
    END;
    IF NOT mc.service_retry_failed_build(v_free, true)
       OR (SELECT count(*) FROM mc.service_claim_pending_builds('w6', 10)) <> 1 THEN
        RAISE EXCEPTION 'fail: the free build was not tried again';
    END IF;
END;
$$;
ROLLBACK;

-- One refund that fails does not stop the sweep, and leaves its build as it was.
BEGIN;
DO $$
DECLARE
    v_user CONSTANT UUID := 'a5500000-0000-4000-8000-000000000001';
    v_paid TEXT;
    v_free TEXT;
    v_swept RECORD;
BEGIN
    v_paid := mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, gen_random_uuid());
    v_free := mc.service_queue_build_on_lot('build550_b', 'build550_free', v_user, gen_random_uuid());
    UPDATE mc.lot_build_log SET wallet_credits_ledger_id = -1 WHERE build_id = v_paid;
    PERFORM mc.service_claim_pending_builds('w1', 10);
    UPDATE mc.lot_build_log SET claimed_at = now() - interval '11 minutes', attempt_count = 5 WHERE build_id IN (v_paid, v_free);
    SELECT * INTO STRICT v_swept FROM mc.service_requeue_stale_claims(600, 128);
    IF (v_swept.requeued_count, v_swept.exhausted_count) <> (0, 1)
       OR (SELECT apply_state FROM mc.lot_build_log WHERE build_id = v_paid) <> 3 THEN
        RAISE EXCEPTION 'fail: a refund that failed was not kept to its own build: %', v_swept;
    END IF;
END;
$$;
ROLLBACK;

-- A build cancelled with its owner's lots is refunded once.
BEGIN;
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a5500000-0000-4000-8000-000000000001';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_build   TEXT;
BEGIN
    v_build := mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, gen_random_uuid());
    BEGIN
        PERFORM mc.service_release_user_lots(v_user);
        RAISE EXCEPTION 'fail: lots with a running build were released unforced';
    EXCEPTION WHEN invalid_parameter_value THEN NULL;
    END;
    IF (SELECT count(*) FROM mc.service_release_user_lots(v_user, true)) <> 2 THEN
        RAISE EXCEPTION 'fail: the lots were not released';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM mc.lot_build_log WHERE build_id = v_build AND apply_state = 4 AND refunded_at IS NOT NULL)
       OR (SELECT (credits, khash) FROM wallet.balance WHERE account_id = v_account) <> (1000::bigint, 100::bigint) THEN
        RAISE EXCEPTION 'fail: the cancelled build was not refunded';
    END IF;
END;
$$;
ROLLBACK;

-- The way down is refused while a refunded build exists, and nothing of it is undone.
\set down `sed -n '/^-- migrate:down/,$p' migrations/20261224034437_mc_paid_builds_finish_or_refund.sql`
BEGIN;
SELECT set_config('build550.down', :'down', true) \g /dev/null
DO $$
DECLARE
    v_user  CONSTANT UUID := 'a5500000-0000-4000-8000-000000000001';
    v_build TEXT;
BEGIN
    IF current_setting('build550.down') NOT LIKE '%DROP COLUMN refunded_at%' THEN
        RAISE EXCEPTION 'fail: the way down was not read from the migration';
    END IF;
    v_build := mc.service_queue_build_on_lot('build550_a', 'build550_paid', v_user, gen_random_uuid());
    PERFORM mc.service_claim_pending_builds('w1', 10);
    PERFORM mc.service_mark_build_failed(v_build, 'w1', 'broken');
    SET CONSTRAINTS ALL IMMEDIATE;
    BEGIN
        EXECUTE current_setting('build550.down');
        RAISE EXCEPTION 'fail: the way down went through with a refunded build';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE 'refunded builds exist%' THEN RAISE; END IF;
    END;
    IF NOT EXISTS (SELECT 1 FROM mc.lot_build_log WHERE build_id = v_build AND refunded_at IS NOT NULL)
       OR NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = 'mc.lot_build_log'::regclass AND conname = 'mc_lot_build_log_refund_chk') THEN
        RAISE EXCEPTION 'fail: the refused way down undid the refund';
    END IF;
END;
$$;
ROLLBACK;

-- The orphan repair answers, dry and for real.
BEGIN;
DO $$
DECLARE
    v_row RECORD;
BEGIN
    UPDATE mc.lot SET state = 3 WHERE lot_id = 'build550_a';
    SELECT * INTO STRICT v_row FROM mc.service_repair_orphan_transitional(true);
    IF v_row.lot_id <> 'build550_a' OR v_row.prior_state <> 3 OR v_row.new_state <> 1
       OR (SELECT state FROM mc.lot WHERE lot_id = 'build550_a') <> 3 THEN
        RAISE EXCEPTION 'fail: wrong dry run: %', v_row;
    END IF;
    SELECT * INTO STRICT v_row FROM mc.service_repair_orphan_transitional(false);
    IF v_row.lot_id <> 'build550_a' OR (SELECT state FROM mc.lot WHERE lot_id = 'build550_a') <> 1 THEN
        RAISE EXCEPTION 'fail: the lot was not repaired: %', v_row;
    END IF;
END;
$$;
ROLLBACK;

-- The exporter's role reads the queue's age and nothing else.
BEGIN;
SELECT mc.service_queue_build_on_lot('build550_a', 'build550_paid', 'a5500000-0000-4000-8000-000000000001', gen_random_uuid());
UPDATE mc.lot_build_log SET queued_at = now() - interval '1 hour' WHERE lot_id = 'build550_a';
SET LOCAL ROLE pg_monitor;
DO $$
DECLARE
    v_stats RECORD;
BEGIN
    SELECT * INTO STRICT v_stats FROM mc.lot_build_queue_stats();
    IF v_stats.unfinished <> 1 OR v_stats.oldest_seconds NOT BETWEEN 3599 AND 3700 THEN
        RAISE EXCEPTION 'fail: wrong queue stats: %', v_stats;
    END IF;
    BEGIN
        PERFORM 1 FROM mc.lot_build_log;
        RAISE EXCEPTION 'fail: pg_monitor reads the build log';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
END;
$$;
ROLLBACK;

DO $$
BEGIN
    IF has_function_privilege('service_role', 'mc._refund_build(text)', 'EXECUTE')
       OR has_function_privilege('service_role', 'mc._fail_build(text, text)', 'EXECUTE')
       OR has_function_privilege('anon', 'public.proxy_list_my_builds(integer)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'public.proxy_list_my_builds(integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a function is open to a role that must not call it';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron')
       AND (SELECT count(*) FROM cron.job WHERE jobname = 'mc-requeue-stale-lot-builds'
                AND schedule = '*/5 * * * *' AND command LIKE '%service_requeue_stale_claims(600, 128)%') <> 1 THEN
        RAISE EXCEPTION 'fail: the stale claim sweep is not scheduled every 5 minutes for claims older than 10';
    END IF;
END;
$$;

-- No mc function has a column it cannot tell from a variable.
BEGIN;
CREATE EXTENSION IF NOT EXISTS plpgsql_check;
DO $$
DECLARE
    v_bad TEXT;
BEGIN
    SELECT string_agg(p.oid::regprocedure || ': ' || c.message, '; ') INTO v_bad
      FROM pg_proc p
      JOIN pg_language l ON l.oid = p.prolang AND l.lanname = 'plpgsql'
     CROSS JOIN LATERAL plpgsql_check_function_tb(p.oid, fatal_errors => false) c
     WHERE p.prorettype <> 'trigger'::regtype
       AND (p.pronamespace = 'mc'::regnamespace
            OR (p.pronamespace = 'public'::regnamespace AND p.prosrc ~ '\mmc\.'))
       AND c.level = 'error';
    IF v_bad IS NOT NULL THEN
        RAISE EXCEPTION 'fail: %', v_bad;
    END IF;
END;
$$;
ROLLBACK;

-- ASSERT_AFTER_DOWN
BEGIN;
DO $$
BEGIN
    BEGIN
        PERFORM mc.service_claim_pending_builds('w1', 1);
        RAISE EXCEPTION 'fail: the old claim worked';
    EXCEPTION WHEN ambiguous_column THEN NULL;
    END;
    BEGIN
        PERFORM mc.service_repair_orphan_transitional(true);
        RAISE EXCEPTION 'fail: the old dry repair worked';
    EXCEPTION WHEN ambiguous_column THEN NULL;
    END;
    BEGIN
        PERFORM mc.service_repair_orphan_transitional(false);
        RAISE EXCEPTION 'fail: the old repair worked';
    EXCEPTION WHEN ambiguous_column THEN NULL;
    END;
    IF EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid = 'mc.lot_build_log'::regclass AND attname ~ 'refund' AND NOT attisdropped)
       OR to_regprocedure('mc._fail_build(text, text)') IS NOT NULL
       OR to_regprocedure('public.proxy_list_my_builds(integer)') IS NOT NULL
       OR has_schema_privilege('pg_monitor', 'mc', 'USAGE') THEN
        RAISE EXCEPTION 'fail: something of the migration is left';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron')
       AND EXISTS (SELECT 1 FROM cron.job WHERE jobname = 'mc-requeue-stale-lot-builds') THEN
        RAISE EXCEPTION 'fail: the sweep is still scheduled';
    END IF;
END;
$$;
ROLLBACK;
DELETE FROM mc.lot WHERE lot_id LIKE 'build550_%';
DELETE FROM mc.schematic WHERE schematic_id LIKE 'build550_%';
