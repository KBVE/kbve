-- A failed build is retried for the player who queued it and for nobody else.

-- SEED
INSERT INTO auth.users (id) VALUES
    ('a1360000-0000-4000-8000-000000000131'),
    ('a1360000-0000-4000-8000-000000000132')
ON CONFLICT DO NOTHING;

INSERT INTO mc.schematic (schematic_id, name, category, resource_path, dims_x, dims_y, dims_z)
VALUES ('retry_owner_test', 'Retry owner test', 'house', 'schematics/retry_owner_test.nbt', 1, 1, 1)
ON CONFLICT DO NOTHING;
INSERT INTO mc.lot (lot_id, world, chunk_x_range, chunk_z_range, anchor_y, owner_user_id, state)
VALUES ('retry_owner_lot', 'kbve:retry_owner_test', '[0,1)', '[0,1)', 64,
        'a1360000-0000-4000-8000-000000000131', 1)
ON CONFLICT DO NOTHING;
INSERT INTO mc.lot_build_log (build_id, lot_id, actor_user_id, action_kind, schematic_id,
        lot_state_before, idempotency_key, apply_state, apply_error, failed_at)
VALUES ('retry_owner_build', 'retry_owner_lot', 'a1360000-0000-4000-8000-000000000131', 0,
        'retry_owner_test', 1, gen_random_uuid(), 2, 'test', now())
ON CONFLICT DO NOTHING;

-- ASSERT_AFTER_UP
BEGIN;
UPDATE mc.lot SET owner_user_id = 'a1360000-0000-4000-8000-000000000132' WHERE lot_id = 'retry_owner_lot';
DO $$
BEGIN
    BEGIN
        PERFORM mc.service_retry_failed_build('retry_owner_build');
    EXCEPTION WHEN insufficient_privilege THEN
        IF SQLERRM NOT LIKE '%changed hands%' THEN RAISE; END IF;
        RETURN;
    END;
    RAISE EXCEPTION 'fail: a build was retried onto the new owner''s lot';
END;
$$;
ROLLBACK;
BEGIN;
DO $$
BEGIN
    IF NOT mc.service_retry_failed_build('retry_owner_build') THEN
        RAISE EXCEPTION 'fail: the owner''s own retry was refused';
    END IF;
END;
$$;
ROLLBACK;

-- One key is one build and one charge, also once the build is done; a new key is a new build.
BEGIN;
UPDATE mc.schematic SET price_credits = 500 WHERE schematic_id = 'retry_owner_test';
DO $$
DECLARE
    v_user    CONSTANT UUID := 'a1360000-0000-4000-8000-000000000131';
    v_account UUID := wallet.ensure_user_account(v_user);
    v_key     UUID := gen_random_uuid();
    v_build   TEXT;
BEGIN
    PERFORM wallet.service_credit(v_account, 'credits', 1000, 'admin', 'test', 'test', NULL, gen_random_uuid());
    v_build := mc.service_queue_build_on_lot('retry_owner_lot', 'retry_owner_test', v_user, v_key);
    IF mc.service_queue_build_on_lot('retry_owner_lot', 'retry_owner_test', v_user, v_key) <> v_build THEN
        RAISE EXCEPTION 'fail: a repeat while building was another build';
    END IF;
    UPDATE mc.lot_build_log SET apply_state = 3, claimed_at = now(), claimed_by = 'test' WHERE build_id = v_build;
    PERFORM mc.service_mark_build_applied(v_build, 'test');
    IF mc.service_queue_build_on_lot('retry_owner_lot', 'retry_owner_test', v_user, v_key) <> v_build THEN
        RAISE EXCEPTION 'fail: a repeat after the build was another build';
    END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_account) <> 500 THEN
        RAISE EXCEPTION 'fail: a repeated key was charged again';
    END IF;
    IF mc.service_queue_build_on_lot('retry_owner_lot', 'retry_owner_test', v_user, gen_random_uuid()) = v_build THEN
        RAISE EXCEPTION 'fail: a new key was not a new build';
    END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_account) <> 0 THEN
        RAISE EXCEPTION 'fail: a new build was not charged';
    END IF;
END;
$$;
ROLLBACK;

-- ASSERT_AFTER_DOWN
BEGIN;
UPDATE mc.lot SET owner_user_id = 'a1360000-0000-4000-8000-000000000132' WHERE lot_id = 'retry_owner_lot';
DO $$
BEGIN
    IF NOT mc.service_retry_failed_build('retry_owner_build') THEN
        RAISE EXCEPTION 'fail: the old retry checked the owner';
    END IF;
END;
$$;
ROLLBACK;
DELETE FROM mc.lot WHERE lot_id = 'retry_owner_lot';
DELETE FROM mc.schematic WHERE schematic_id = 'retry_owner_test';
