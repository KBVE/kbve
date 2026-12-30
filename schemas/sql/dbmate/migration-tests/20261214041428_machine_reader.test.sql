-- Companion test fixtures for 20261214041428_machine_reader.
-- Run via: ./test-migration.sh 20261214041428_machine_reader
--
-- The claims under test: machine_reader reads every row's slug, kind,
-- upstream, status, masks and seats through its own RLS policy and sees no
-- row without it, and cannot read notes or display text (not even in a
-- WHERE), write or delete a row, or run the list. After down it reads nothing.

-- SEED

-- ASSERT_AFTER_UP

DO $$
DECLARE
    got text[];
BEGIN
    SET LOCAL ROLE machine_reader;
    SELECT array_agg(slug || '|' || kind || '|' || upstream_ref || '|' || status || '|'
                     || staff_caps || '|' || rental_caps || '|' || seats ORDER BY slug)
      INTO got
      FROM machine.machines;
    RESET ROLE;
    IF got IS NULL
       OR NOT got @> ARRAY['kasm-vpn|kasm_workspace|kasm/kasm-vpn|active|95|0|1',
                          'win-2-gmktec|vibeshine_host|vibeshine-config|active|223|0|4',
                          'windows-builder|kubevirt_vm|angelscript/windows-builder|active|71|0|4'] THEN
        RAISE EXCEPTION 'fail: machine_reader sees %', got;
    END IF;
END $$;

DO $$
BEGIN
    SET LOCAL ROLE machine_reader;
    BEGIN
        PERFORM notes FROM machine.machines;
        RAISE EXCEPTION 'fail: machine_reader read notes';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM detail FROM machine.machines;
        RAISE EXCEPTION 'fail: machine_reader read detail';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM * FROM machine.machines;
        RAISE EXCEPTION 'fail: machine_reader read whole rows';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM slug FROM machine.machines WHERE notes IS NOT NULL;
        RAISE EXCEPTION 'fail: machine_reader filtered on notes';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        DELETE FROM machine.machines WHERE slug = 'windows-builder';
        RAISE EXCEPTION 'fail: machine_reader deleted a machine';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        UPDATE machine.machines SET status = 'retired' WHERE slug = 'windows-builder';
        RAISE EXCEPTION 'fail: machine_reader retired a machine';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        INSERT INTO machine.machines (slug, name, kind, upstream_ref, staff_caps, rental_caps)
        VALUES ('mx-r', 'mx-r', 'kubevirt_vm', 'angelscript/mx-r', 3, 0);
        RAISE EXCEPTION 'fail: machine_reader added a machine';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM public.kbve_machine_list();
        RAISE EXCEPTION 'fail: machine_reader ran the list';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    RESET ROLE;
END $$;

BEGIN;
DROP POLICY machine_reader_read ON machine.machines;
DO $$
DECLARE
    n bigint;
BEGIN
    SET LOCAL ROLE machine_reader;
    SELECT count(slug) INTO n FROM machine.machines;
    RESET ROLE;
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: machine_reader sees % rows without its policy', n;
    END IF;
END $$;
ROLLBACK;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'machine'
                    AND policyname = 'machine_reader_read') THEN
        RAISE EXCEPTION 'fail: the policy did not survive the rollback';
    END IF;
END $$;

-- The migration itself, rerun against a role CNPG made with each attribute.
\set mr_up `sed -n '/^-- migrate:up/,/^-- migrate:down/p' migrations/20261214041428_machine_reader.sql`
\set mr_down `sed -n '/^-- migrate:down/,$p' migrations/20261214041428_machine_reader.sql`
SELECT set_config('mr_test.up', :'mr_up', false) AS up, set_config('mr_test.down', :'mr_down', false) AS down \gset mr_cfg_

BEGIN;
DO $$
BEGIN
    EXECUTE current_setting('mr_test.down');
    EXECUTE current_setting('mr_test.up');
    IF NOT has_column_privilege('machine_reader', 'machine.machines', 'slug', 'SELECT') THEN
        RAISE EXCEPTION 'fail: the rerun up did not grant';
    END IF;
END $$;
ROLLBACK;

DO $$
DECLARE
    attr text;
    msg text;
BEGIN
    FOREACH attr IN ARRAY ARRAY['SUPERUSER', 'BYPASSRLS', 'CREATEROLE', 'CREATEDB', 'REPLICATION'] LOOP
        BEGIN
            EXECUTE format('ALTER ROLE machine_reader %s', attr);
            EXECUTE current_setting('mr_test.down');
            EXECUTE current_setting('mr_test.up');
            RAISE EXCEPTION 'fail: up accepted machine_reader with %', attr;
        EXCEPTION WHEN raise_exception THEN
            GET STACKED DIAGNOSTICS msg = MESSAGE_TEXT;
            -- A superuser reads every column, so the column check refuses it first.
            IF msg <> 'machine_reader holds role attributes or memberships beyond a login'
               AND NOT (attr = 'SUPERUSER' AND msg = 'machine_reader reads machine.machines.id') THEN
                RAISE EXCEPTION '%', msg;
            END IF;
        END;
    END LOOP;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'machine_reader'
                AND (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication)) THEN
        RAISE EXCEPTION 'fail: an attribute outlived its subtransaction';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF has_schema_privilege('machine_reader', 'machine', 'USAGE')
       OR has_any_column_privilege('machine_reader', 'machine.machines', 'SELECT') THEN
        RAISE EXCEPTION 'fail: machine_reader still reads the inventory after down';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'machine'
                AND policyname = 'machine_reader_read') THEN
        RAISE EXCEPTION 'fail: machine_reader_read left after down';
    END IF;
END $$;
