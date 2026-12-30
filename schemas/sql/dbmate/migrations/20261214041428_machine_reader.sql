-- migrate:up

-- desktop-proxy and dashboard-proxy read the machine inventory with their own
-- login: what a machine is, where its upstream is and who may do what on it,
-- never its notes or display text, and they write nothing.
-- Plan: docs/plans/vm-flow/machine-inventory.md, phase 2.
--
-- CNPG owns the login and its password (managed.roles); this only makes sure
-- the role exists, so the grants have a subject whichever runs first.

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'machine_reader') THEN
        CREATE ROLE machine_reader NOLOGIN;
    END IF;
END $$;

GRANT USAGE ON SCHEMA machine TO machine_reader;
GRANT SELECT (slug, kind, upstream_ref, status, staff_caps, rental_caps, seats)
    ON machine.machines TO machine_reader;
CREATE POLICY machine_reader_read ON machine.machines FOR SELECT TO machine_reader USING (true);

DO $$
DECLARE
    c text;
BEGIN
    FOREACH c IN ARRAY ARRAY['slug', 'kind', 'upstream_ref', 'status', 'staff_caps', 'rental_caps', 'seats'] LOOP
        IF NOT has_column_privilege('machine_reader', 'machine.machines', c, 'SELECT') THEN
            RAISE EXCEPTION 'machine_reader cannot read machine.machines.%', c;
        END IF;
    END LOOP;
    FOREACH c IN ARRAY ARRAY['id', 'name', 'holds_secrets', 'region', 'detail', 'notes', 'created_at', 'updated_at'] LOOP
        IF has_column_privilege('machine_reader', 'machine.machines', c, 'SELECT') THEN
            RAISE EXCEPTION 'machine_reader reads machine.machines.%', c;
        END IF;
    END LOOP;
    IF has_table_privilege('machine_reader', 'machine.machines', 'SELECT')
       OR has_table_privilege('machine_reader', 'machine.machines', 'INSERT')
       OR has_table_privilege('machine_reader', 'machine.machines', 'UPDATE')
       OR has_table_privilege('machine_reader', 'machine.machines', 'DELETE')
       OR has_table_privilege('machine_reader', 'machine.machines', 'TRUNCATE')
       OR has_any_column_privilege('machine_reader', 'machine.machines', 'UPDATE')
       OR has_any_column_privilege('machine_reader', 'machine.machines', 'INSERT')
       OR has_schema_privilege('machine_reader', 'machine', 'CREATE')
       OR has_function_privilege('machine_reader', 'machine.staff_caps_for(integer, integer, text, boolean, boolean)', 'EXECUTE')
       OR has_function_privilege('machine_reader', 'machine.trg_machines_guard()', 'EXECUTE')
       OR has_function_privilege('machine_reader', 'public.kbve_machine_list()', 'EXECUTE')
       OR NOT EXISTS (SELECT 1 FROM pg_policies
                       WHERE schemaname = 'machine' AND tablename = 'machines'
                         AND policyname = 'machine_reader_read' AND cmd = 'SELECT'
                         AND roles = ARRAY['machine_reader']::name[]) THEN
        RAISE EXCEPTION 'machine_reader can do more than read the inventory columns';
    END IF;
    -- CNPG may have made the role first, with whatever it was given.
    IF EXISTS (SELECT 1 FROM pg_roles
                WHERE rolname = 'machine_reader'
                  AND (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication))
       OR EXISTS (SELECT 1 FROM pg_auth_members
                   WHERE member = 'machine_reader'::regrole) THEN
        RAISE EXCEPTION 'machine_reader holds role attributes or memberships beyond a login';
    END IF;
END $$;

-- migrate:down

DROP POLICY IF EXISTS machine_reader_read ON machine.machines;
REVOKE SELECT (slug, kind, upstream_ref, status, staff_caps, rental_caps, seats)
    ON machine.machines FROM machine_reader;
REVOKE ALL ON machine.machines FROM machine_reader;
REVOKE ALL ON SCHEMA machine FROM machine_reader;
