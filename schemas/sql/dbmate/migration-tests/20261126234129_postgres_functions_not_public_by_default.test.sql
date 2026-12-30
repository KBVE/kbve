-- Companion test fixtures for 20261126234129_postgres_functions_not_public_by_default.
-- Run via: ./test-migration.sh 20261126234129_postgres_functions_not_public_by_default
--
-- After up, a function postgres creates in public is not executable by PUBLIC,
-- and one in extensions still is. After down, PUBLIC gets the public one again.

-- SEED

-- ASSERT_AFTER_UP

CREATE FUNCTION public._defaults_probe_fn() RETURNS INTEGER LANGUAGE sql AS $$ SELECT 1 $$;
CREATE FUNCTION extensions._defaults_probe_fn() RETURNS INTEGER LANGUAGE sql AS $$ SELECT 1 $$;

DO $$
BEGIN
    IF (SELECT proowner FROM pg_proc WHERE oid = 'public._defaults_probe_fn()'::regprocedure)
       <> 'postgres'::regrole THEN
        RAISE EXCEPTION 'fail: the probe is not owned by postgres, so it tests nothing';
    END IF;
    IF has_function_privilege('public', 'public._defaults_probe_fn()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a new postgres function in public is still executable by PUBLIC';
    END IF;
    IF NOT has_function_privilege('public', 'extensions._defaults_probe_fn()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a new postgres function in extensions lost PUBLIC EXECUTE';
    END IF;
END;
$$;

DROP FUNCTION public._defaults_probe_fn();
DROP FUNCTION extensions._defaults_probe_fn();

-- ASSERT_AFTER_DOWN

CREATE FUNCTION public._defaults_probe_fn() RETURNS INTEGER LANGUAGE sql AS $$ SELECT 1 $$;
CREATE FUNCTION extensions._defaults_probe_fn() RETURNS INTEGER LANGUAGE sql AS $$ SELECT 1 $$;

DO $$
BEGIN
    IF NOT has_function_privilege('public', 'public._defaults_probe_fn()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore PUBLIC EXECUTE on postgres functions';
    END IF;
    IF NOT has_function_privilege('public', 'extensions._defaults_probe_fn()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down took PUBLIC EXECUTE off postgres functions in extensions';
    END IF;
END;
$$;

DROP FUNCTION public._defaults_probe_fn();
DROP FUNCTION extensions._defaults_probe_fn();
