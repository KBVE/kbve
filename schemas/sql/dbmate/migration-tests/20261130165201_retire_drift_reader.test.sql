-- Companion test fixtures for 20261130165201_retire_drift_reader.
-- Run via: ./test-migration.sh 20261130165201_retire_drift_reader

-- SEED

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'drift_reader') THEN
        RAISE EXCEPTION 'fail: drift_reader still exists';
    END IF;
    IF to_regprocedure('dbmate.drift_cron_jobs()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: dbmate.drift_cron_jobs still exists';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF NOT has_function_privilege('drift_reader', 'dbmate.drift_cron_jobs()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore drift_reader''s cron listing';
    END IF;
    IF NOT has_column_privilege('drift_reader', 'dbmate.schema_migrations', 'version', 'SELECT') THEN
        RAISE EXCEPTION 'fail: down did not restore drift_reader''s version read';
    END IF;
END $$;
