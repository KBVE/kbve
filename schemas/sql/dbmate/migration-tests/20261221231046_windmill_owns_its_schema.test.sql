-- Companion test fixtures for 20261221231046_windmill_owns_its_schema.
-- Run via: ./test-migration.sh 20261221231046_windmill_owns_its_schema

-- SEED
-- One of each kind of object Windmill's own migrations leave behind.
DROP TABLE IF EXISTS windmill.own_policy, windmill.own_job CASCADE;
DROP SEQUENCE IF EXISTS windmill.own_loose_seq;
DROP TYPE IF EXISTS windmill.own_kind, windmill.own_pair CASCADE;
DROP FUNCTION IF EXISTS windmill.own_count();

CREATE TYPE windmill.own_kind AS ENUM ('script', 'flow');
CREATE TYPE windmill.own_pair AS (a int, b text);
CREATE SEQUENCE windmill.own_loose_seq;
CREATE TABLE windmill.own_job (
    id bigserial PRIMARY KEY,
    n int GENERATED ALWAYS AS IDENTITY,
    kind windmill.own_kind NOT NULL
);
CREATE VIEW windmill.own_job_view AS SELECT id FROM windmill.own_job;
CREATE TABLE windmill.own_policy (id int PRIMARY KEY, job bigint REFERENCES windmill.own_job (id));
ALTER TABLE windmill.own_policy ENABLE ROW LEVEL SECURITY;
CREATE POLICY see_none ON windmill.own_policy FOR ALL TO windmill_user USING (false);
CREATE FUNCTION windmill.own_count() RETURNS bigint LANGUAGE sql SECURITY DEFINER
    SET search_path = '' AS 'SELECT count(*) FROM windmill.own_policy';
INSERT INTO windmill.own_job (kind) VALUES ('script');
INSERT INTO windmill.own_policy VALUES (1, 1);

-- ASSERT_AFTER_UP
DO $$
DECLARE
    n int;
    stray text;
BEGIN
    SELECT string_agg(name, ', ') INTO stray FROM (
        SELECT nspname::text AS name, nspowner AS owner FROM pg_namespace WHERE nspname = 'windmill'
        UNION ALL SELECT relname, relowner FROM pg_class WHERE relnamespace = 'windmill'::regnamespace
        UNION ALL SELECT proname, proowner FROM pg_proc WHERE pronamespace = 'windmill'::regnamespace
        UNION ALL SELECT typname, typowner FROM pg_type WHERE typnamespace = 'windmill'::regnamespace) o
     WHERE owner <> 'windmill'::regrole;
    IF stray IS NOT NULL THEN
        RAISE EXCEPTION 'fail: windmill does not own %', stray;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_class WHERE relowner = 'windmill'::regrole
                  AND relnamespace NOT IN ('windmill'::regnamespace, 'pg_toast'::regnamespace)) THEN
        RAISE EXCEPTION 'fail: windmill owns something outside its schema';
    END IF;

    -- What a Windmill upgrade does: DDL as windmill, then use it as windmill_user.
    SET LOCAL ROLE windmill;
    CREATE TABLE windmill.own_upgrade (id bigserial PRIMARY KEY, v text);
    CREATE FUNCTION windmill.own_upgrade_fn() RETURNS int LANGUAGE sql AS 'SELECT 1';
    ALTER TABLE windmill.own_job ADD COLUMN extra text;
    CREATE POLICY see_all ON windmill.own_policy FOR SELECT TO windmill_admin USING (true);
    SELECT count(*) INTO n FROM windmill.own_policy;
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: the owner is filtered by row security';
    END IF;

    SET LOCAL ROLE windmill_user;
    INSERT INTO windmill.own_upgrade (v) VALUES ('x');
    PERFORM windmill.own_upgrade_fn();
    SELECT count(*) INTO n FROM windmill.own_policy;
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: windmill_user is no longer filtered by row security';
    END IF;
    IF windmill.own_count() <> 1 THEN
        RAISE EXCEPTION 'fail: a SECURITY DEFINER function lost its owner''s reach';
    END IF;
    RESET ROLE;

    IF has_function_privilege('anon', 'windmill.own_upgrade_fn()', 'EXECUTE')
       OR has_table_privilege('authenticated', 'windmill.own_upgrade', 'SELECT') THEN
        RAISE EXCEPTION 'fail: an API role reaches what windmill creates';
    END IF;
    DROP TABLE windmill.own_upgrade;
    DROP FUNCTION windmill.own_upgrade_fn();

    IF has_table_privilege('windmill', 'auth.users', 'SELECT')
       OR has_schema_privilege('windmill', 'wallet', 'USAGE')
       OR has_schema_privilege('windmill', 'cron', 'USAGE')
       OR has_schema_privilege('windmill', 'public', 'CREATE')
       OR has_function_privilege('windmill_user', 'windmill.enforce_policy_rls(boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: windmill reaches beyond its schema';
    END IF;

    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        IF (SELECT array_agg(username::text) FROM cron.job
             WHERE command LIKE '%windmill.%') IS DISTINCT FROM ARRAY['windmill'] THEN
            RAISE EXCEPTION 'fail: a superuser cron job runs code windmill can replace';
        END IF;
    END IF;
END $$;

-- The hourly job's work, done as the role it runs as.
DROP TABLE windmill.own_policy;
SET ROLE windmill;
CREATE TABLE windmill.own_policy (id int PRIMARY KEY);
INSERT INTO windmill.own_policy VALUES (1);
CREATE POLICY admin_policy ON windmill.own_policy FOR ALL TO windmill_admin USING (true);
DO $$ BEGIN
    IF windmill.enforce_policy_rls(false) <> 1 THEN
        RAISE EXCEPTION 'fail: windmill cannot heal row security drift on its own table';
    END IF;
END $$;
RESET ROLE;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    stray text;
BEGIN
    SELECT string_agg(name, ', ') INTO stray FROM (
        SELECT nspname::text AS name, nspowner AS owner FROM pg_namespace WHERE nspname = 'windmill'
        UNION ALL SELECT relname, relowner FROM pg_class WHERE relnamespace = 'windmill'::regnamespace
        UNION ALL SELECT proname, proowner FROM pg_proc WHERE pronamespace = 'windmill'::regnamespace
        UNION ALL SELECT typname, typowner FROM pg_type WHERE typnamespace = 'windmill'::regnamespace) o
     WHERE owner <> 'postgres'::regrole;
    IF stray IS NOT NULL THEN
        RAISE EXCEPTION 'fail: rollback left % with another owner', stray;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_default_acl WHERE defaclrole = 'windmill'::regrole)
       OR EXISTS (SELECT 1 FROM pg_auth_members WHERE member = 'windmill'::regrole) THEN
        RAISE EXCEPTION 'fail: rollback left windmill default privileges or memberships';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        IF (SELECT array_agg(username::text) FROM cron.job
             WHERE jobname = 'windmill-enforce-policy-rls') IS DISTINCT FROM ARRAY['postgres'] THEN
            RAISE EXCEPTION 'fail: rollback did not give the sweep back to postgres';
        END IF;
    END IF;
END $$;
