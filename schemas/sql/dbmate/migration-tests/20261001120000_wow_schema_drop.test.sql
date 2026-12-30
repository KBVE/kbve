-- Companion test fixtures for 20261001120000_wow_schema_drop.
-- Run via: ./test-migration.sh 20261001120000_wow_schema_drop

-- SEED

-- A linked row, so the drop is exercised against a table holding data.
INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000071')
ON CONFLICT (id) DO NOTHING;

INSERT INTO wow.account (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000071', 'WOWDROPTEST')
ON CONFLICT DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'wow') THEN
        RAISE EXCEPTION 'fail: schema wow still exists';
    END IF;
    IF to_regprocedure('public.proxy_get_wow_account()') IS NOT NULL
       OR to_regprocedure('public.service_claim_wow_account(uuid)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a public wow wrapper survived';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    -- Structure back, rows gone: down replays the schema, not the data.
    IF to_regclass('wow.account') IS NULL THEN
        RAISE EXCEPTION 'fail: down should recreate wow.account';
    END IF;
    IF to_regprocedure('public.proxy_get_wow_account()') IS NULL THEN
        RAISE EXCEPTION 'fail: down should recreate the public wrappers';
    END IF;
    IF EXISTS (SELECT 1 FROM wow.account) THEN
        RAISE EXCEPTION 'fail: down restored rows it cannot have';
    END IF;
END;
$$;
