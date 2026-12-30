-- Companion test fixtures for 20261213220305_machine_schema_init.
-- Run via: ./test-migration.sh 20261213220305_machine_schema_init
--
-- The claims under test: win-2-gmktec and windows-builder are seeded as staff
-- machines that hold secrets, and no path turns either into a rental: no
-- update of audience, flag, kind or upstream, no delete and re-insert, no
-- second spelling of a Secret, no second kind for one box. A rental is a
-- one-seat VM in `rentals` that holds no secrets. service_role only reads, and
-- reads through its policy; anon and authenticated reach nothing; service_role
-- cannot run or own the guard. After down the schema is gone.
--
-- Supabase's service_role has BYPASSRLS, so the policy is tested through
-- roles made inside a rolled-back transaction: one a member of service_role
-- without BYPASSRLS, one not a member.

-- SEED

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF (SELECT count(*) FROM machine.machines
         WHERE audience = 'staff' AND status = 'active' AND holds_secrets
           AND (slug, kind, upstream_ref) IN (
               ('win-2-gmktec', 'vibeshine_host', 'vibeshine-config'),
               ('windows-builder', 'kubevirt_vm', 'angelscript/windows-builder'))) <> 2 THEN
        RAISE EXCEPTION 'fail: the gmktec and windows-builder are not seeded as staff machines holding secrets';
    END IF;
END $$;

-- Each attempt must fail with the named error; anything else, or success, fails the test.
CREATE FUNCTION pg_temp.refused(p_sql text, p_state text, p_what text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    BEGIN
        EXECUTE p_sql;
    EXCEPTION WHEN OTHERS THEN
        IF SQLSTATE = p_state THEN
            RETURN;
        END IF;
        RAISE EXCEPTION 'fail: % failed with % (%), want %', p_what, SQLSTATE, SQLERRM, p_state;
    END;
    RAISE EXCEPTION 'fail: % was allowed', p_what;
END;
$$;

DO $$
BEGIN
    -- The seeded boxes stay staff.
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET audience = 'rental' WHERE slug = 'win-2-gmktec'$q$,
                            '23514', 'renting the gmktec');
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET holds_secrets = false WHERE slug = 'windows-builder'$q$,
                            '23514', 'clearing windows-builder''s flag');
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET upstream_ref = 'other-config' WHERE slug = 'win-2-gmktec'$q$,
                            '23514', 'repointing the gmktec');
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET kind = 'kasm_workspace' WHERE slug = 'win-2-gmktec'$q$,
                            '23514', 'changing the gmktec''s kind');

    -- Delete and re-insert.
    PERFORM pg_temp.refused($q$DELETE FROM machine.machines WHERE slug = 'win-2-gmktec'$q$,
                            '23514', 'deleting the gmktec');
    PERFORM pg_temp.refused($q$TRUNCATE machine.machines$q$, '23514', 'truncating the inventory');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, audience, upstream_ref, holds_secrets)
                              VALUES ('gmk-rent', 'gmk', 'vibeshine_host', 'rental', 'vibeshine-config', false)$q$,
                            '23514', 'listing the gmktec''s Secret as a rental');

    -- One box, one spelling, one kind.
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('gmk-2', 'gmk', 'vibeshine_host', 'kbve/vibeshine-config')$q$,
                            '23514', 'a Secret spelled with its namespace');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('gmk-3', 'gmk', 'vibeshine_host', 'vibeshine-config')$q$,
                            '23505', 'a second row for the gmktec''s Secret');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('gmk-4', 'gmk', 'kasm_workspace', 'vibeshine-config')$q$,
                            '23514', 'the gmktec''s Secret as a Kasm workspace');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('wb-2', 'wb', 'kubevirt_vm', 'kasm/windows-builder')$q$,
                            '23514', 'a VM in the kasm namespace');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('wb-3', 'wb', 'kubevirt_vm', 'windows-builder')$q$,
                            '23514', 'a VM without its namespace');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('leaky', 'leaky', 'vibeshine_host', 'https://user:pw@192.0.2.5:47990')$q$,
                            '23514', 'an upstream URL');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('Bad/Slug', 'bad', 'kasm_workspace', 'kasm/bad')$q$,
                            '23514', 'a slug that is not a URL segment');

    -- What a rental is.
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, audience, upstream_ref)
                              VALUES ('rent-1', 'rent-1', 'kubevirt_vm', 'rental', 'rentals/rent-1')$q$,
                            '23514', 'a rental holding secrets by default');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, audience, upstream_ref, holds_secrets)
                              VALUES ('rent-1', 'rent-1', 'kubevirt_vm', 'rental', 'angelscript/rent-1', false)$q$,
                            '23514', 'a rental outside rentals');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, audience, upstream_ref, holds_secrets, seats)
                              VALUES ('rent-1', 'rent-1', 'kubevirt_vm', 'rental', 'rentals/rent-1', false, 2)$q$,
                            '23514', 'a rental with two seats');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref)
                              VALUES ('rent-1', 'rent-1', 'kubevirt_vm', 'rentals/rent-1')$q$,
                            '23514', 'a staff machine in rentals');
END $$;

-- A rental row cannot be repointed at a staff box.
DO $$
DECLARE
    made timestamptz;
BEGIN
    INSERT INTO machine.machines (slug, name, kind, audience, upstream_ref, holds_secrets)
    VALUES ('rent-2', 'rent-2', 'kubevirt_vm', 'rental', 'rentals/rent-2', false)
    RETURNING created_at INTO made;
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET upstream_ref = 'angelscript/windows-builder' WHERE slug = 'rent-2'$q$,
                            '23514', 'repointing a rental at windows-builder');
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET upstream_ref = 'rentals/rent-3' WHERE slug = 'rent-2'$q$,
                            '23514', 'repointing a rental at another rental VM');
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET audience = 'staff' WHERE slug = 'rent-2'$q$,
                            '23514', 'making a rentals VM staff');
    UPDATE machine.machines SET created_at = made - interval '1 day', status = 'active' WHERE slug = 'rent-2';
    IF (SELECT created_at FROM machine.machines WHERE slug = 'rent-2') IS DISTINCT FROM made THEN
        RAISE EXCEPTION 'fail: created_at was rewritten';
    END IF;
    UPDATE machine.machines SET status = 'retired' WHERE slug = 'rent-2';
END $$;

DO $$
BEGIN
    IF has_table_privilege('anon', 'machine.machines', 'SELECT')
       OR has_table_privilege('authenticated', 'machine.machines', 'SELECT')
       OR has_schema_privilege('anon', 'machine', 'USAGE')
       OR has_schema_privilege('authenticated', 'machine', 'USAGE') THEN
        RAISE EXCEPTION 'fail: anon or authenticated can reach the machine table';
    END IF;
    IF NOT has_table_privilege('service_role', 'machine.machines', 'SELECT')
       OR has_table_privilege('service_role', 'machine.machines', 'INSERT')
       OR has_table_privilege('service_role', 'machine.machines', 'UPDATE')
       OR has_table_privilege('service_role', 'machine.machines', 'DELETE')
       OR has_table_privilege('service_role', 'machine.machines', 'TRUNCATE') THEN
        RAISE EXCEPTION 'fail: service_role can do other than read';
    END IF;
    IF has_function_privilege('service_role', 'machine.trg_machines_guard()', 'EXECUTE')
       OR (SELECT proowner FROM pg_proc WHERE oid = 'machine.trg_machines_guard()'::regprocedure)
          = 'service_role'::regrole THEN
        RAISE EXCEPTION 'fail: service_role can run or drop the guard';
    END IF;
    IF NOT (SELECT relrowsecurity AND relforcerowsecurity FROM pg_class
             WHERE oid = 'machine.machines'::regclass) THEN
        RAISE EXCEPTION 'fail: row level security is not forced';
    END IF;
END $$;

BEGIN;
CREATE ROLE machine_test_member NOLOGIN NOBYPASSRLS INHERIT IN ROLE service_role;
CREATE ROLE machine_test_stranger NOLOGIN NOBYPASSRLS;
GRANT USAGE ON SCHEMA machine TO machine_test_stranger;
GRANT SELECT ON machine.machines TO machine_test_stranger;
SET LOCAL ROLE machine_test_member;
DO $$
BEGIN
    IF (SELECT count(*) FROM machine.machines WHERE slug IN ('win-2-gmktec', 'windows-builder')) <> 2 THEN
        RAISE EXCEPTION 'fail: the service_role policy does not let its members read';
    END IF;
END $$;
SET LOCAL ROLE machine_test_stranger;
DO $$
BEGIN
    IF (SELECT count(*) FROM machine.machines) <> 0 THEN
        RAISE EXCEPTION 'fail: a role with SELECT and no policy reads rows';
    END IF;
END $$;
ROLLBACK;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regnamespace('machine') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the machine schema survived down';
    END IF;
END $$;
