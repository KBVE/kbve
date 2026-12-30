-- migrate:up

-- Windmill logs in as its own role, `windmill`, and owns its schema, so its
-- workers stop holding the superuser URL (#131).
-- Plan: docs/plans/per-service-db-roles/README.md, section 2.
--
-- CNPG owns the login and its password (managed.roles); this only makes sure
-- the role exists, so the ownership has a subject whichever runs first.

-- Each ALTER takes an exclusive lock on a live queue table: fail and retry
-- rather than queue Windmill's workers behind it.
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '60s';

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'windmill') THEN
        -- LOGIN because pg_cron refuses a job for a role without it. It has no
        -- password until CNPG sets one.
        CREATE ROLE windmill LOGIN;
    END IF;
END $$;

-- Windmill runs requests under SET ROLE to one of these.
GRANT windmill_user, windmill_admin TO windmill;

ALTER SCHEMA windmill OWNER TO windmill;

-- Not REASSIGN OWNED BY postgres: that moves every schema in the database.
DO $$
DECLARE
    stmt text;
BEGIN
    FOR stmt IN
        SELECT format('ALTER %s %s OWNER TO windmill',
                      CASE c.relkind WHEN 'v' THEN 'VIEW' WHEN 'm' THEN 'MATERIALIZED VIEW'
                                     WHEN 'S' THEN 'SEQUENCE' WHEN 'f' THEN 'FOREIGN TABLE' ELSE 'TABLE' END,
                      c.oid::regclass)
          FROM pg_class c
         WHERE c.relnamespace = 'windmill'::regnamespace
           AND c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f')
           -- A serial or identity sequence follows its table and refuses its own ALTER.
           AND NOT EXISTS (SELECT 1 FROM pg_depend d
                            WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid
                              AND c.relkind = 'S' AND d.deptype IN ('a', 'i'))
        UNION ALL
        SELECT format('ALTER ROUTINE %s OWNER TO windmill', p.oid::regprocedure)
          FROM pg_proc p
         WHERE p.pronamespace = 'windmill'::regnamespace
        UNION ALL
        SELECT format('ALTER TYPE %s OWNER TO windmill', t.oid::regtype)
          FROM pg_type t
          LEFT JOIN pg_class c ON c.oid = t.typrelid
         WHERE t.typnamespace = 'windmill'::regnamespace
           AND (t.typtype IN ('e', 'd', 'r') OR c.relkind = 'c')
    LOOP
        EXECUTE stmt;
    END LOOP;
END $$;

-- The existing defaults are FOR ROLE postgres. Without these, the next Windmill
-- upgrade creates tables windmill_user cannot touch.
ALTER DEFAULT PRIVILEGES FOR ROLE windmill IN SCHEMA windmill
    GRANT ALL ON TABLES TO windmill_user, windmill_admin;
ALTER DEFAULT PRIVILEGES FOR ROLE windmill IN SCHEMA windmill
    GRANT ALL ON SEQUENCES TO windmill_user, windmill_admin;
ALTER DEFAULT PRIVILEGES FOR ROLE windmill IN SCHEMA windmill
    GRANT EXECUTE ON FUNCTIONS TO windmill_user, windmill_admin;
-- Only a global default can take PUBLIC's EXECUTE away.
ALTER DEFAULT PRIVILEGES FOR ROLE windmill REVOKE EXECUTE ON FUNCTIONS FROM PUBLIC;

-- The schema's owner can replace enforce_policy_rls, so running it as postgres
-- would hand Windmill's scripts a superuser.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid) FROM cron.job WHERE jobname = 'windmill-enforce-policy-rls';
        PERFORM cron.schedule_in_database(
            'windmill-enforce-policy-rls', '17 * * * *',
            'SELECT windmill.enforce_policy_rls(false);',
            current_database(), 'windmill');
    END IF;
END $$;

DO $$
DECLARE
    stray text;
BEGIN
    SELECT string_agg(o.name, ', ') INTO stray
      FROM (SELECT c.oid::regclass::text AS name, c.relowner AS owner
              FROM pg_class c WHERE c.relnamespace = 'windmill'::regnamespace
            UNION ALL
            SELECT p.oid::regprocedure::text, p.proowner
              FROM pg_proc p WHERE p.pronamespace = 'windmill'::regnamespace
            UNION ALL
            SELECT t.oid::regtype::text, t.typowner
              FROM pg_type t WHERE t.typnamespace = 'windmill'::regnamespace) o
     WHERE o.owner <> 'windmill'::regrole;
    IF stray IS NOT NULL THEN
        RAISE EXCEPTION 'windmill does not own: %', stray;
    END IF;

    -- An owner is only exempt from row security that is not forced.
    SELECT string_agg(c.oid::regclass::text, ', ') INTO stray
      FROM pg_class c
     WHERE c.relnamespace = 'windmill'::regnamespace AND c.relforcerowsecurity;
    IF stray IS NOT NULL THEN
        RAISE EXCEPTION 'row security is forced on windmill as owner of: %', stray;
    END IF;

    -- CNPG may have made the role first, with whatever it was given.
    IF EXISTS (SELECT 1 FROM pg_roles
                WHERE rolname = 'windmill'
                  AND (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication))
       OR EXISTS (SELECT 1 FROM pg_auth_members
                   WHERE member = 'windmill'::regrole
                     AND roleid NOT IN ('windmill_user'::regrole, 'windmill_admin'::regrole)) THEN
        RAISE EXCEPTION 'windmill holds role attributes or memberships beyond its own';
    END IF;
    IF NOT pg_has_role('windmill', 'windmill_user', 'SET')
       OR NOT pg_has_role('windmill', 'windmill_admin', 'SET') THEN
        RAISE EXCEPTION 'windmill cannot switch to its group roles';
    END IF;
END $$;

-- migrate:down

-- Windmill must be back on the postgres URL before this runs.
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '60s';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid) FROM cron.job WHERE jobname = 'windmill-enforce-policy-rls';
        PERFORM cron.schedule('windmill-enforce-policy-rls', '17 * * * *',
            'SELECT windmill.enforce_policy_rls(false);');
    END IF;
END $$;

ALTER DEFAULT PRIVILEGES FOR ROLE windmill GRANT EXECUTE ON FUNCTIONS TO PUBLIC;
ALTER DEFAULT PRIVILEGES FOR ROLE windmill IN SCHEMA windmill
    REVOKE EXECUTE ON FUNCTIONS FROM windmill_user, windmill_admin;
ALTER DEFAULT PRIVILEGES FOR ROLE windmill IN SCHEMA windmill
    REVOKE ALL ON SEQUENCES FROM windmill_user, windmill_admin;
ALTER DEFAULT PRIVILEGES FOR ROLE windmill IN SCHEMA windmill
    REVOKE ALL ON TABLES FROM windmill_user, windmill_admin;

DO $$
DECLARE
    stmt text;
BEGIN
    FOR stmt IN
        SELECT format('ALTER %s %s OWNER TO postgres',
                      CASE c.relkind WHEN 'v' THEN 'VIEW' WHEN 'm' THEN 'MATERIALIZED VIEW'
                                     WHEN 'S' THEN 'SEQUENCE' WHEN 'f' THEN 'FOREIGN TABLE' ELSE 'TABLE' END,
                      c.oid::regclass)
          FROM pg_class c
         WHERE c.relnamespace = 'windmill'::regnamespace
           AND c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f')
           AND NOT EXISTS (SELECT 1 FROM pg_depend d
                            WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid
                              AND c.relkind = 'S' AND d.deptype IN ('a', 'i'))
        UNION ALL
        SELECT format('ALTER ROUTINE %s OWNER TO postgres', p.oid::regprocedure)
          FROM pg_proc p
         WHERE p.pronamespace = 'windmill'::regnamespace
        UNION ALL
        SELECT format('ALTER TYPE %s OWNER TO postgres', t.oid::regtype)
          FROM pg_type t
          LEFT JOIN pg_class c ON c.oid = t.typrelid
         WHERE t.typnamespace = 'windmill'::regnamespace
           AND (t.typtype IN ('e', 'd', 'r') OR c.relkind = 'c')
    LOOP
        EXECUTE stmt;
    END LOOP;
END $$;

ALTER SCHEMA windmill OWNER TO postgres;

REVOKE windmill_user, windmill_admin FROM windmill;
