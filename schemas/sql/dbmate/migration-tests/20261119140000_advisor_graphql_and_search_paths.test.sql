-- Companion test fixtures for 20261119140000_advisor_graphql_and_search_paths.
-- Run via: ./test-migration.sh 20261119140000_advisor_graphql_and_search_paths
--
-- After up: pg_graphql is gone, and every listed helper that exists pins
-- search_path and still returns what it did. After down: pg_graphql is back
-- and the helpers no longer pin it.

-- SEED

CREATE EXTENSION IF NOT EXISTS pg_graphql WITH SCHEMA graphql;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_unpinned TEXT;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_graphql') THEN
        RAISE EXCEPTION 'fail: pg_graphql is still installed';
    END IF;

    SELECT string_agg(p.oid::regprocedure::text, ', ') INTO v_unpinned
    FROM pg_proc p
    WHERE p.oid::regprocedure::text IN (
        'update_updated_at_column()', 'gen_ulid()', 'user_search(text)',
        'wallet.marketplace_fee(bigint)', 'mail.ingest_recipient_cap()',
        'mail.outbound_daily_cap()', 'referral.reward_policy_touch()',
        'mc.trg_lot_updated_at()', 'inventory.max_stack_qty()'
    )
      AND NOT coalesce(p.proconfig, '{}') @> ARRAY['search_path=""'];
    IF v_unpinned IS NOT NULL THEN
        RAISE EXCEPTION 'fail: still unpinned: %', v_unpinned;
    END IF;

    IF length(public.gen_ulid()) <> 32 THEN
        RAISE EXCEPTION 'fail: gen_ulid changed shape';
    END IF;
    IF to_regprocedure('wallet.marketplace_fee(bigint)') IS NOT NULL
       AND wallet.marketplace_fee(250) <> 2 THEN
        RAISE EXCEPTION 'fail: marketplace_fee changed';
    END IF;
    IF to_regprocedure('mail.outbound_daily_cap()') IS NOT NULL AND mail.outbound_daily_cap() <> 20 THEN
        RAISE EXCEPTION 'fail: outbound_daily_cap changed';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_graphql') THEN
        RAISE EXCEPTION 'fail: down did not restore pg_graphql';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_proc WHERE oid = 'public.gen_ulid()'::regprocedure AND proconfig IS NOT NULL) THEN
        RAISE EXCEPTION 'fail: down left gen_ulid pinned';
    END IF;
END
$$;
