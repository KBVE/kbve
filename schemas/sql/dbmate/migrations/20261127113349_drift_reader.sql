-- migrate:up

-- The sql-drift-fingerprint CronJob (kube/kilobase/manifests/sql-drift.yaml)
-- runs prod-parity.sql as drift_reader on a standby. CNPG owns LOGIN and the
-- password; this makes sure the role exists so the grants have a subject.
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'drift_reader') THEN
        CREATE ROLE drift_reader NOLOGIN;
    END IF;
END $$;

ALTER ROLE drift_reader SET default_transaction_read_only = on;
ALTER ROLE drift_reader SET statement_timeout = '2min';

GRANT USAGE ON SCHEMA dbmate TO drift_reader;
GRANT SELECT (version) ON dbmate.schema_migrations TO drift_reader;

-- cron.job's RLS shows a role only its own jobs.
CREATE OR REPLACE FUNCTION dbmate.drift_cron_jobs()
    RETURNS TABLE (jobname text, schedule text, command_md5 text)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path = ''
AS $$ SELECT j.jobname, j.schedule, md5(j.command) FROM cron.job j $$;

-- dbmate is exempt from 20261126234129's default revoke.
REVOKE ALL ON FUNCTION dbmate.drift_cron_jobs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION dbmate.drift_cron_jobs() TO drift_reader;

-- migrate:down

DROP FUNCTION dbmate.drift_cron_jobs();
REVOKE SELECT (version) ON dbmate.schema_migrations FROM drift_reader;
REVOKE USAGE ON SCHEMA dbmate FROM drift_reader;
ALTER ROLE drift_reader RESET statement_timeout;
ALTER ROLE drift_reader RESET default_transaction_read_only;
-- The role is left: CNPG owns it once kilobase syncs.
