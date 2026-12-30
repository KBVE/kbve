-- Mirror of dbmate/migrations/20261213220305_machine_schema_init.sql,
-- 20261214040520_machine_caps.sql and 20261214041428_machine_reader.sql (up),
-- without the rows they seed and mark.
-- The shape comes from schemas/proto/kbve/vm/v1/vm_machine.proto.

CREATE SCHEMA IF NOT EXISTS machine;
REVOKE ALL ON SCHEMA machine FROM PUBLIC, anon, authenticated;
GRANT USAGE ON SCHEMA machine TO service_role;

CREATE DOMAIN machine.kind AS text
    CHECK (VALUE IN ('vibeshine_host', 'kubevirt_vm', 'kasm_workspace'));
CREATE DOMAIN machine.status AS text
    CHECK (VALUE IN ('active', 'maintenance', 'retired'));

-- upstream_ref has one spelling per kind, and the kinds' spellings never
-- overlap: a Secret name (no '/'), `kasm/<deployment>`, or `<namespace>/<vm>`
-- outside kasm. Only a VM in `rentals` carries rental bits, and every VM there
-- does. MachineCap bits: 0x01 LIST, 0x02 VIEW, 0x04 CONTROL, 0x08 CLIPBOARD,
-- 0x10 AUDIO, 0x20 FILES, 0x40 POWER, 0x80 END_SESSIONS.
CREATE TABLE machine.machines (
    id            TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    slug          TEXT NOT NULL UNIQUE
                  CHECK (slug ~ '^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$'),
    name          TEXT NOT NULL
                  CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 80),
    kind          machine.kind NOT NULL,
    status        machine.status NOT NULL DEFAULT 'maintenance',
    upstream_ref  TEXT NOT NULL UNIQUE,
    seats         SMALLINT NOT NULL DEFAULT 1 CHECK (seats BETWEEN 1 AND 64),
    holds_secrets BOOLEAN NOT NULL DEFAULT true,
    region        TEXT CHECK (region ~ '^[a-z0-9][a-z0-9-]{0,31}$'),
    detail        TEXT CHECK (detail = btrim(detail) AND char_length(detail) BETWEEN 1 AND 120),
    notes         TEXT CHECK (char_length(notes) BETWEEN 1 AND 2000),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    staff_caps    INTEGER NOT NULL,
    rental_caps   INTEGER NOT NULL,
    CONSTRAINT machines_upstream_shape CHECK (CASE kind
        WHEN 'vibeshine_host' THEN
            upstream_ref ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
        WHEN 'kasm_workspace' THEN
            upstream_ref ~ '^kasm/[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
        WHEN 'kubevirt_vm' THEN
            upstream_ref ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?/[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
            AND upstream_ref NOT LIKE 'kasm/%'
    END),
    CONSTRAINT machines_caps_known CHECK (
        staff_caps BETWEEN 0 AND 255 AND rental_caps BETWEEN 0 AND 255
    ),
    CONSTRAINT machines_caps_listed CHECK (
        (staff_caps = 0 OR staff_caps & 1 = 1) AND (rental_caps = 0 OR rental_caps & 1 = 1)
    ),
    CONSTRAINT machines_rental_is_a_rentals_vm CHECK (
        (rental_caps <> 0) = (kind = 'kubevirt_vm' AND upstream_ref LIKE 'rentals/%')
    ),
    CONSTRAINT machines_rental_holds_no_secrets CHECK (rental_caps = 0 OR NOT holds_secrets),
    CONSTRAINT machines_rental_one_seat CHECK (rental_caps = 0 OR seats = 1),
    CONSTRAINT machines_rental_never_ends_sessions CHECK (rental_caps & 128 = 0),
    CONSTRAINT machines_rental_screen_is_the_renters CHECK (
        rental_caps = 0 OR staff_caps & ~(1 | 64 | 128) = 0
    )
);
COMMENT ON TABLE machine.machines IS
    'A machine reached through dashboard-proxy or desktop-proxy, who may use it, and the name its upstream is found by. Rows are retired, never deleted.';
COMMENT ON COLUMN machine.machines.holds_secrets IS
    'Runs more than its user''s session (a CI runner, a WireGuard peer, cluster credentials). Never rental, and never cleared once set.';
COMMENT ON COLUMN machine.machines.staff_caps IS
    'MachineCap bits staff may hold here. No column default: every row is marked when it is added.';
COMMENT ON COLUMN machine.machines.rental_caps IS
    'MachineCap bits a lease holder gets. Non-zero exactly on a rentals/ KubeVirt VM, which holds no secrets.';

-- A row stays bound to its box: kind and upstream never change, a box that
-- held secrets keeps the flag, and no row is deleted to be added again.
CREATE FUNCTION machine.trg_machines_guard()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF TG_OP <> 'UPDATE' THEN
        RAISE EXCEPTION 'machines are retired, not deleted' USING ERRCODE = '23514';
    END IF;
    IF NEW.id IS DISTINCT FROM OLD.id
       OR NEW.kind IS DISTINCT FROM OLD.kind
       OR NEW.upstream_ref IS DISTINCT FROM OLD.upstream_ref THEN
        RAISE EXCEPTION 'machine %: id, kind and upstream_ref are fixed', OLD.slug
            USING ERRCODE = '23514';
    END IF;
    IF OLD.holds_secrets AND NOT NEW.holds_secrets THEN
        RAISE EXCEPTION 'machine % held secrets and cannot be cleared', OLD.slug
            USING ERRCODE = '23514';
    END IF;
    NEW.created_at := OLD.created_at;
    NEW.updated_at := now();
    RETURN NEW;
END;
$$;

CREATE TRIGGER machines_guard
    BEFORE UPDATE OR DELETE ON machine.machines
    FOR EACH ROW EXECUTE FUNCTION machine.trg_machines_guard();
CREATE TRIGGER machines_no_truncate
    BEFORE TRUNCATE ON machine.machines
    FOR EACH STATEMENT EXECUTE FUNCTION machine.trg_machines_guard();

REVOKE ALL ON FUNCTION machine.trg_machines_guard() FROM PUBLIC, anon, authenticated, service_role;

-- The bits of a staff mask a caller holds, by their staff grants and the
-- machine's status: LIST..AUDIO (0x1f) with DASHBOARD_VIEW, all with MANAGE.
-- Staff without MANAGE get nothing on a rentable machine.
CREATE FUNCTION machine.staff_caps_for(p_caps integer, p_rental_caps integer, p_status text, p_view boolean, p_manage boolean)
RETURNS integer
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT CASE
        WHEN NOT p_view OR p_status = 'retired' THEN 0
        WHEN NOT p_manage AND (p_status = 'maintenance' OR p_rental_caps <> 0) THEN 0
        WHEN p_manage THEN p_caps
        ELSE p_caps & 31
    END;
$$;

ALTER FUNCTION machine.staff_caps_for(integer, integer, text, boolean, boolean) OWNER TO postgres;
REVOKE ALL ON FUNCTION machine.staff_caps_for(integer, integer, text, boolean, boolean)
    FROM PUBLIC, anon, authenticated, service_role;

ALTER TABLE machine.machines ENABLE ROW LEVEL SECURITY;
ALTER TABLE machine.machines FORCE ROW LEVEL SECURITY;
CREATE POLICY service_role_read ON machine.machines FOR SELECT TO service_role USING (true);
REVOKE ALL ON machine.machines FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT ON machine.machines TO service_role;

-- The proxies' login: the inventory columns, never notes or display text.
GRANT USAGE ON SCHEMA machine TO machine_reader;
GRANT SELECT (slug, kind, upstream_ref, status, staff_caps, rental_caps, seats)
    ON machine.machines TO machine_reader;
CREATE POLICY machine_reader_read ON machine.machines FOR SELECT TO machine_reader USING (true);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles
                WHERE rolname = 'machine_reader'
                  AND (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication))
       OR EXISTS (SELECT 1 FROM pg_auth_members
                   WHERE member = 'machine_reader'::regrole) THEN
        RAISE EXCEPTION 'machine_reader holds role attributes or memberships beyond a login';
    END IF;
END $$;

DO $$
BEGIN
    IF has_table_privilege('anon', 'machine.machines', 'SELECT')
       OR has_table_privilege('authenticated', 'machine.machines', 'SELECT')
       OR has_table_privilege('service_role', 'machine.machines', 'INSERT')
       OR has_table_privilege('service_role', 'machine.machines', 'UPDATE')
       OR has_table_privilege('service_role', 'machine.machines', 'DELETE')
       OR has_table_privilege('service_role', 'machine.machines', 'TRUNCATE')
       OR has_schema_privilege('authenticated', 'machine', 'USAGE')
       OR has_function_privilege('service_role', 'machine.trg_machines_guard()', 'EXECUTE')
       OR pg_has_role('service_role',
                      (SELECT proowner FROM pg_proc WHERE oid = 'machine.trg_machines_guard()'::regprocedure),
                      'USAGE') THEN
        RAISE EXCEPTION 'machine.machines is reachable beyond a service_role read';
    END IF;
END $$;
