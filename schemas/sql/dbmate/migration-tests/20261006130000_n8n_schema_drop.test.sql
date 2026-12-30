-- Companion test fixtures for 20261006130000_n8n_schema_drop.
-- Run via: ./test-migration.sh 20261006130000_n8n_schema_drop

-- SEED

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'n8n') THEN
        RAISE EXCEPTION 'fail: schema n8n still exists';
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_default_acl a
        LEFT JOIN pg_namespace n ON n.oid = a.defaclnamespace
        WHERE a.defaclnamespace <> 0 AND n.oid IS NULL
    ) THEN
        RAISE EXCEPTION 'fail: default privileges outlived their schema';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'n8n') THEN
        RAISE EXCEPTION 'fail: down should recreate schema n8n';
    END IF;
    IF has_schema_privilege('anon', 'n8n', 'USAGE')
       OR has_schema_privilege('authenticated', 'n8n', 'USAGE') THEN
        RAISE EXCEPTION 'fail: down must keep anon/authenticated out of n8n';
    END IF;
    IF NOT has_schema_privilege('service_role', 'n8n', 'USAGE') THEN
        RAISE EXCEPTION 'fail: down should grant service_role USAGE on n8n';
    END IF;
END;
$$;
