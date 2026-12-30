-- migrate:up

-- ============================================================
-- MACHINE — the machines people drive through the dashboard: Vibeshine hosts,
-- KubeVirt VMs, Kasm workspaces. Values are kbve.vm.v1 vm_machine.proto's enum
-- names without their prefix, lowercased. Nothing writes the table but
-- migrations; service_role reads it.
--
-- Source of truth: schemas/proto/kbve/vm/v1/vm_machine.proto
-- Plan: docs/plans/vm-flow/machine-inventory.md
-- ============================================================

CREATE SCHEMA IF NOT EXISTS machine;
REVOKE ALL ON SCHEMA machine FROM PUBLIC, anon, authenticated;
GRANT USAGE ON SCHEMA machine TO service_role;

CREATE DOMAIN machine.kind AS text
    CHECK (VALUE IN ('vibeshine_host', 'kubevirt_vm', 'kasm_workspace'));
CREATE DOMAIN machine.audience AS text
    CHECK (VALUE IN ('staff', 'rental'));
CREATE DOMAIN machine.status AS text
    CHECK (VALUE IN ('active', 'maintenance', 'retired'));

-- upstream_ref has one spelling per kind, and the kinds' spellings never
-- overlap: a Secret name (no '/'), `kasm/<deployment>`, or `<namespace>/<vm>`
-- outside kasm. Only a VM in `rentals` is rental, and every VM there is.
CREATE TABLE machine.machines (
    id            TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    slug          TEXT NOT NULL UNIQUE
                  CHECK (slug ~ '^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$'),
    name          TEXT NOT NULL
                  CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 80),
    kind          machine.kind NOT NULL,
    audience      machine.audience NOT NULL DEFAULT 'staff',
    status        machine.status NOT NULL DEFAULT 'maintenance',
    upstream_ref  TEXT NOT NULL UNIQUE,
    seats         SMALLINT NOT NULL DEFAULT 1 CHECK (seats BETWEEN 1 AND 64),
    holds_secrets BOOLEAN NOT NULL DEFAULT true,
    region        TEXT CHECK (region ~ '^[a-z0-9][a-z0-9-]{0,31}$'),
    detail        TEXT CHECK (detail = btrim(detail) AND char_length(detail) BETWEEN 1 AND 120),
    notes         TEXT CHECK (char_length(notes) BETWEEN 1 AND 2000),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT machines_upstream_shape CHECK (CASE kind
        WHEN 'vibeshine_host' THEN
            upstream_ref ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
        WHEN 'kasm_workspace' THEN
            upstream_ref ~ '^kasm/[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
        WHEN 'kubevirt_vm' THEN
            upstream_ref ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?/[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
            AND upstream_ref NOT LIKE 'kasm/%'
    END),
    CONSTRAINT machines_rental_is_a_rentals_vm CHECK (
        (audience = 'rental') = (kind = 'kubevirt_vm' AND upstream_ref LIKE 'rentals/%')
    ),
    CONSTRAINT machines_rental_holds_no_secrets CHECK (audience = 'staff' OR NOT holds_secrets),
    CONSTRAINT machines_rental_one_seat CHECK (audience = 'staff' OR seats = 1)
);
COMMENT ON TABLE machine.machines IS
    'A machine reached through dashboard-proxy or desktop-proxy, who may use it, and the name its upstream is found by. Rows are retired, never deleted.';
COMMENT ON COLUMN machine.machines.holds_secrets IS
    'Runs more than its user''s session (a CI runner, a WireGuard peer, cluster credentials). Never rental, and never cleared once set.';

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

INSERT INTO machine.machines (slug, name, kind, audience, status, upstream_ref, seats, holds_secrets, detail)
VALUES ('win-2-gmktec', 'win-2-gmktec', 'vibeshine_host', 'staff', 'active', 'vibeshine-config', 4, true,
        'Windows · GMKtec M6 · Vibeshine'),
       ('windows-builder', 'windows-builder', 'kubevirt_vm', 'staff', 'active', 'angelscript/windows-builder', 4, true,
        'Windows · KubeVirt · GitLab runner');

ALTER TABLE machine.machines ENABLE ROW LEVEL SECURITY;
ALTER TABLE machine.machines FORCE ROW LEVEL SECURITY;
CREATE POLICY service_role_read ON machine.machines FOR SELECT TO service_role USING (true);
REVOKE ALL ON machine.machines FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT ON machine.machines TO service_role;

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

-- migrate:down

DROP SCHEMA IF EXISTS machine CASCADE;
