-- Companion test fixtures for 20261130194858_rentearth_profile_rpc_reads_name_level.
-- Run via: ./test-migration.sh 20261130194858_rentearth_profile_rpc_reads_name_level

-- SEED

-- ASSERT_AFTER_UP

DO $$
DECLARE
    cols text;
BEGIN
    SELECT string_agg(a, ',' ORDER BY o) INTO cols
    FROM pg_proc p, unnest(p.proargnames, p.proargmodes::text[]) WITH ORDINALITY AS t(a, m, o)
    WHERE p.oid = 'rentearth.get_characters_for_profile(uuid)'::regprocedure AND m = 't';
    IF cols IS DISTINCT FROM 'first_name,level,last_login_at' THEN
        RAISE EXCEPTION 'fail: returns %', cols;
    END IF;
    IF pg_get_userbyid((SELECT proowner FROM pg_proc WHERE oid = 'rentearth.get_characters_for_profile(uuid)'::regprocedure)) <> 'service_role' THEN
        RAISE EXCEPTION 'fail: owner';
    END IF;
    IF has_function_privilege('anon', 'rentearth.get_characters_for_profile(uuid)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'rentearth.get_characters_for_profile(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: callable by anon or authenticated';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'rentearth.get_characters_for_profile(uuid)'::regprocedure
          AND 'total_playtime_seconds' = ANY (proargnames)
    ) THEN
        RAISE EXCEPTION 'fail: down did not restore the full summary';
    END IF;
END $$;
