-- migrate:up

-- Migrations run as postgres, which had no global default ACL, so PUBLIC could
-- execute every function they created. Schema-scoped REVOKEs (20260709180000,
-- 20261117110000) cannot remove a global default; this one does. A function
-- that anon or authenticated must call, including a helper used in a column
-- default, CHECK or policy, is now granted to them by name.
ALTER DEFAULT PRIVILEGES FOR ROLE postgres REVOKE EXECUTE ON FUNCTIONS FROM PUBLIC;

-- Extension upgrades (pg_cron's land in cron, pg_durable's in df) and
-- Windmill's own migrations create functions as postgres in these schemas and
-- expect PUBLIC to keep them.
DO $mig$
DECLARE
    s text;
BEGIN
    FOREACH s IN ARRAY ARRAY['extensions', 'net', 'dbmate', 'pg_catalog', 'cron', 'df', 'windmill'] LOOP
        IF to_regnamespace(s) IS NOT NULL THEN
            EXECUTE format('ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA %I GRANT EXECUTE ON FUNCTIONS TO PUBLIC', s);
        END IF;
    END LOOP;
END
$mig$;

-- migrate:down

ALTER DEFAULT PRIVILEGES FOR ROLE postgres GRANT EXECUTE ON FUNCTIONS TO PUBLIC;

DO $mig$
DECLARE
    s text;
BEGIN
    FOREACH s IN ARRAY ARRAY['extensions', 'net', 'dbmate', 'pg_catalog', 'cron', 'df', 'windmill'] LOOP
        IF to_regnamespace(s) IS NOT NULL THEN
            EXECUTE format('ALTER DEFAULT PRIVILEGES FOR ROLE postgres IN SCHEMA %I REVOKE EXECUTE ON FUNCTIONS FROM PUBLIC', s);
        END IF;
    END LOOP;
END
$mig$;
