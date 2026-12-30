-- migrate:up

-- The restore drill fingerprints the restored copy as postgres, so nothing
-- reads production as drift_reader. CNPG holds it at ensure: absent.
DROP FUNCTION IF EXISTS dbmate.drift_cron_jobs();

DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'drift_reader') THEN
        REVOKE SELECT (version) ON dbmate.schema_migrations FROM drift_reader;
        REVOKE USAGE ON SCHEMA dbmate FROM drift_reader;
        DROP ROLE drift_reader;
    END IF;
END $$;

-- migrate:down

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'drift_reader') THEN
        CREATE ROLE drift_reader NOLOGIN;
    END IF;
END $$;

ALTER ROLE drift_reader SET default_transaction_read_only = on;
ALTER ROLE drift_reader SET statement_timeout = '2min';

GRANT USAGE ON SCHEMA dbmate TO drift_reader;
GRANT SELECT (version) ON dbmate.schema_migrations TO drift_reader;

CREATE OR REPLACE FUNCTION dbmate.drift_cron_jobs()
    RETURNS TABLE (jobname text, schedule text, command_md5 text)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path = ''
AS $$ SELECT j.jobname, j.schedule, md5(j.command) FROM cron.job j $$;

REVOKE ALL ON FUNCTION dbmate.drift_cron_jobs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION dbmate.drift_cron_jobs() TO drift_reader;
