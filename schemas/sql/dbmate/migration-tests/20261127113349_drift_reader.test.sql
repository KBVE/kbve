-- Companion test fixtures for 20261127113349_drift_reader.
-- Run via: ./test-migration.sh 20261127113349_drift_reader

-- SEED

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'drift_reader'
          AND NOT rolsuper AND NOT rolcreatedb AND NOT rolcreaterole
          AND NOT rolbypassrls AND NOT rolreplication
    ) THEN
        RAISE EXCEPTION 'fail: drift_reader is missing or holds more than read';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_db_role_setting s JOIN pg_roles r ON r.oid = s.setrole
        WHERE r.rolname = 'drift_reader' AND s.setdatabase = 0
          AND 'default_transaction_read_only=on' = ANY (s.setconfig)
    ) THEN
        RAISE EXCEPTION 'fail: drift_reader sessions are not read-only by default';
    END IF;
    IF NOT has_column_privilege('drift_reader', 'dbmate.schema_migrations', 'version', 'SELECT') THEN
        RAISE EXCEPTION 'fail: drift_reader cannot read the applied versions';
    END IF;
    IF has_table_privilege('drift_reader', 'dbmate.schema_migrations', 'INSERT') THEN
        RAISE EXCEPTION 'fail: drift_reader can write dbmate.schema_migrations';
    END IF;
    IF NOT has_function_privilege('drift_reader', 'dbmate.drift_cron_jobs()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: drift_reader cannot list cron jobs';
    END IF;
    IF has_function_privilege('anon', 'dbmate.drift_cron_jobs()', 'EXECUTE')
       OR has_function_privilege('authenticated', 'dbmate.drift_cron_jobs()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: dbmate.drift_cron_jobs is callable beyond drift_reader';
    END IF;
    IF has_schema_privilege('drift_reader', 'auth', 'USAGE')
       OR has_schema_privilege('drift_reader', 'cron', 'USAGE') THEN
        RAISE EXCEPTION 'fail: drift_reader reaches auth or cron directly';
    END IF;
    IF (SELECT count(*) FROM dbmate.drift_cron_jobs()) <> (SELECT count(*) FROM cron.job) THEN
        RAISE EXCEPTION 'fail: dbmate.drift_cron_jobs does not list every cron job';
    END IF;
END
$$;

SET ROLE drift_reader;
DO $$
BEGIN
    IF (SELECT count(*) FROM dbmate.drift_cron_jobs()) = 0 AND EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        RAISE NOTICE 'no cron jobs on this replica';
    END IF;
    PERFORM version FROM dbmate.schema_migrations LIMIT 1;
END
$$;
RESET ROLE;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('dbmate.drift_cron_jobs()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: down left dbmate.drift_cron_jobs';
    END IF;
    IF has_schema_privilege('drift_reader', 'dbmate', 'USAGE') THEN
        RAISE EXCEPTION 'fail: down left drift_reader USAGE on dbmate';
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_db_role_setting s JOIN pg_roles r ON r.oid = s.setrole
        WHERE r.rolname = 'drift_reader'
    ) THEN
        RAISE EXCEPTION 'fail: down left drift_reader settings';
    END IF;
END
$$;
