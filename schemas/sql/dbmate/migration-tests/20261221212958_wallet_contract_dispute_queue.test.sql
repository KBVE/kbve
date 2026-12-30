-- Companion test fixtures for 20261221212958_wallet_contract_dispute_queue.
-- Run via: ./test-migration.sh 20261221212958_wallet_contract_dispute_queue

-- SEED
INSERT INTO auth.users (id) VALUES
    ('c0351000-0000-4000-8000-000000000001'),  -- poster
    ('c0351000-0000-4000-8000-000000000002'),  -- taker
    ('c0351000-0000-4000-8000-000000000003'),  -- arbiter
    ('c0351000-0000-4000-8000-000000000004'),  -- staff, USER_VIEW | USER_MANAGE
    ('c0351000-0000-4000-8000-000000000005')   -- nobody
ON CONFLICT DO NOTHING;

INSERT INTO staff.members (user_id, permissions) VALUES
    ('c0351000-0000-4000-8000-000000000004', x'00000c00'::int)
ON CONFLICT (user_id) DO UPDATE SET permissions = EXCLUDED.permissions;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_poster  UUID := 'c0351000-0000-4000-8000-000000000001';
    v_taker   UUID := 'c0351000-0000-4000-8000-000000000002';
    v_arbiter UUID := 'c0351000-0000-4000-8000-000000000003';
    v_staff   UUID := 'c0351000-0000-4000-8000-000000000004';
    v_id      UUID;
    v_queued  UUID[];
BEGIN
    BEGIN
        PERFORM wallet.service_contract_dispute_queue('c0351000-0000-4000-8000-000000000005', 10);
        RAISE EXCEPTION 'fail: a non-staff user read the dispute queue';
    EXCEPTION WHEN SQLSTATE 'P2003' THEN NULL;
    END;

    INSERT INTO wallet.arbiter (user_id, granted_by) VALUES (v_arbiter, v_staff)
    ON CONFLICT (user_id) DO UPDATE SET revoked_at = NULL, revoked_by = NULL;
    PERFORM wallet.service_credit(a.id, 'credits', 100, 'admin', 'queue test', NULL, NULL, gen_random_uuid())
       FROM wallet.account a WHERE a.kind = 'user' AND a.user_id = v_poster;

    v_id := wallet.service_contract_propose(v_poster, 'poster', v_taker, v_arbiter, 'credits',
        '[{"title": "work", "amount": 100}]', 0, NULL, NULL, NULL, gen_random_uuid());
    PERFORM wallet.service_contract_accept(v_taker, v_id, 1, gen_random_uuid());
    PERFORM wallet.service_contract_accept(v_arbiter, v_id, 1, gen_random_uuid());
    PERFORM wallet.service_contract_dispute(v_taker, v_id, 'not done');

    SELECT array_agg((j ->> 'contract_id')::UUID) INTO v_queued
      FROM wallet.service_contract_dispute_queue(v_staff, 100) j;
    IF v_id = ANY (COALESCE(v_queued, '{}')) THEN
        RAISE EXCEPTION 'fail: a dispute the arbiter still holds is in the staff queue';
    END IF;

    PERFORM wallet.service_contract_decline(v_arbiter, v_id, 'conflict of interest');
    SELECT array_agg((j ->> 'contract_id')::UUID) INTO v_queued
      FROM wallet.service_contract_dispute_queue(v_staff, 100) j;
    IF NOT v_id = ANY (COALESCE(v_queued, '{}')) THEN
        RAISE EXCEPTION 'fail: an escalated dispute is missing from the staff queue';
    END IF;

    PERFORM wallet.service_contract_decide(v_staff, v_id, 1, 0, 'refund', gen_random_uuid());
    SELECT array_agg((j ->> 'contract_id')::UUID) INTO v_queued
      FROM wallet.service_contract_dispute_queue(v_staff, 100) j;
    IF v_id = ANY (COALESCE(v_queued, '{}')) THEN
        RAISE EXCEPTION 'fail: a decided contract is still in the staff queue';
    END IF;

    IF has_function_privilege('authenticated', 'wallet.service_contract_dispute_queue(uuid, integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated may call the dispute queue';
    END IF;
END;
$$;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        IF NOT EXISTS (SELECT 1 FROM cron.job WHERE jobname = 'contract-expire-disputes') THEN
            RAISE EXCEPTION 'fail: pg_cron present but contract-expire-disputes not registered';
        END IF;
    ELSE
        RAISE NOTICE 'pg_cron not installed locally; skipping schedule registration assertion';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('wallet.service_contract_dispute_queue(uuid, integer)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: service_contract_dispute_queue still present after rollback';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron')
       AND EXISTS (SELECT 1 FROM cron.job WHERE jobname = 'contract-expire-disputes') THEN
        RAISE EXCEPTION 'fail: contract-expire-disputes still scheduled after rollback';
    END IF;
END;
$$;
