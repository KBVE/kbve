-- Companion test fixtures for 20261117110000_supabase_admin_defaults_close_anon.
-- Run via: ./test-migration.sh 20261117110000_supabase_admin_defaults_close_anon
--
-- After up, a table, sequence and function supabase_admin creates in public
-- reach authenticated but not anon. After down, anon gets them again.

-- SEED

-- ASSERT_AFTER_UP

SET ROLE supabase_admin;
CREATE TABLE public._defaults_probe (id BIGSERIAL PRIMARY KEY);
CREATE FUNCTION public._defaults_probe_fn() RETURNS INTEGER LANGUAGE sql AS $$ SELECT 1 $$;
RESET ROLE;

DO $$
BEGIN
    IF has_table_privilege('anon', 'public._defaults_probe', 'SELECT')
       OR has_table_privilege('anon', 'public._defaults_probe', 'INSERT') THEN
        RAISE EXCEPTION 'fail: a new supabase_admin table is still open to anon';
    END IF;
    IF has_sequence_privilege('anon', 'public._defaults_probe_id_seq', 'USAGE') THEN
        RAISE EXCEPTION 'fail: a new supabase_admin sequence is still open to anon';
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_proc p, aclexplode(p.proacl) a
         WHERE p.oid = 'public._defaults_probe_fn()'::regprocedure
           AND a.grantee = 'anon'::regrole
    ) THEN
        RAISE EXCEPTION 'fail: a new supabase_admin function still names anon';
    END IF;
    IF NOT has_table_privilege('authenticated', 'public._defaults_probe', 'SELECT') THEN
        RAISE EXCEPTION 'fail: authenticated lost its default on new supabase_admin tables';
    END IF;
END;
$$;

DROP FUNCTION public._defaults_probe_fn();
DROP TABLE public._defaults_probe;

-- ASSERT_AFTER_DOWN

SET ROLE supabase_admin;
CREATE TABLE public._defaults_probe (id BIGSERIAL PRIMARY KEY);
RESET ROLE;

DO $$
BEGIN
    IF NOT has_table_privilege('anon', 'public._defaults_probe', 'SELECT') THEN
        RAISE EXCEPTION 'fail: down did not restore anon''s default on supabase_admin tables';
    END IF;
END;
$$;

DROP TABLE public._defaults_probe;
