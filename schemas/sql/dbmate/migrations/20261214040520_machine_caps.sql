-- migrate:up

-- Every machine is marked with what staff and what a renter may do on it, as
-- kbve.vm.v1.MachineCap masks, in place of the one-word audience.
-- Plan: docs/plans/vm-flow/machine-inventory.md, phase 1b.
--
--   0x01 LIST    0x02 VIEW   0x04 CONTROL  0x08 CLIPBOARD
--   0x10 AUDIO   0x20 FILES  0x40 POWER    0x80 END_SESSIONS
--
-- Staff reach LIST..AUDIO (0x1f) with DASHBOARD_VIEW, the rest with
-- DASHBOARD_MANAGE as well.

ALTER TABLE machine.machines
    ADD COLUMN staff_caps  INTEGER NOT NULL DEFAULT 0,
    ADD COLUMN rental_caps INTEGER NOT NULL DEFAULT 0;

-- win-2-gmktec: all but FILES. windows-builder, a CI runner: LIST, VIEW,
-- CONTROL and POWER. kasm-vpn: all but FILES and END_SESSIONS.
UPDATE machine.machines
   SET staff_caps = CASE slug
           WHEN 'win-2-gmktec' THEN 223
           WHEN 'windows-builder' THEN 71
           WHEN 'kasm-vpn' THEN 95
           ELSE 3
       END
 WHERE audience = 'staff';
UPDATE machine.machines SET rental_caps = 31 WHERE audience = 'rental';

ALTER TABLE machine.machines
    DROP CONSTRAINT machines_rental_is_a_rentals_vm,
    DROP CONSTRAINT machines_rental_holds_no_secrets,
    DROP CONSTRAINT machines_rental_one_seat,
    DROP COLUMN audience,
    ALTER COLUMN staff_caps DROP DEFAULT,
    ALTER COLUMN rental_caps DROP DEFAULT,
    ADD CONSTRAINT machines_caps_known CHECK (
        staff_caps BETWEEN 0 AND 255 AND rental_caps BETWEEN 0 AND 255
    ),
    ADD CONSTRAINT machines_caps_listed CHECK (
        (staff_caps = 0 OR staff_caps & 1 = 1) AND (rental_caps = 0 OR rental_caps & 1 = 1)
    ),
    ADD CONSTRAINT machines_rental_is_a_rentals_vm CHECK (
        (rental_caps <> 0) = (kind = 'kubevirt_vm' AND upstream_ref LIKE 'rentals/%')
    ),
    ADD CONSTRAINT machines_rental_holds_no_secrets CHECK (rental_caps = 0 OR NOT holds_secrets),
    ADD CONSTRAINT machines_rental_one_seat CHECK (rental_caps = 0 OR seats = 1),
    ADD CONSTRAINT machines_rental_never_ends_sessions CHECK (rental_caps & 128 = 0),
    ADD CONSTRAINT machines_rental_screen_is_the_renters CHECK (
        rental_caps = 0 OR staff_caps & ~(1 | 64 | 128) = 0
    );

DROP DOMAIN machine.audience;

COMMENT ON COLUMN machine.machines.staff_caps IS
    'MachineCap bits staff may hold here. No column default: every row is marked when it is added.';
COMMENT ON COLUMN machine.machines.rental_caps IS
    'MachineCap bits a lease holder gets. Non-zero exactly on a rentals/ KubeVirt VM, which holds no secrets.';

-- The bits of a staff mask a caller holds, by their staff grants and the
-- machine's status. Staff without MANAGE get nothing on a rentable machine.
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

-- kbve.vm.v1.MachineList: the staff machines on which the caller holds LIST,
-- each with the bits they hold. Rental machines join with leases (phase 4).
-- Never upstream_ref or notes.
CREATE OR REPLACE FUNCTION public.kbve_machine_list()
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_uid    uuid := (SELECT auth.uid());
    v_view   boolean;
    v_manage boolean;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    v_view := authz.has_permission(v_uid, x'00000100'::int);
    v_manage := authz.has_permission(v_uid, x'00000200'::int);

    RETURN jsonb_build_object('machines', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
                   'slug', c.slug,
                   'name', c.name,
                   'kind', c.kind,
                   'status', c.status,
                   'seats', c.seats,
                   'region', c.region,
                   'detail', c.detail,
                   'caps', c.caps
               ) ORDER BY c.name, c.slug)
          FROM (SELECT m.slug, m.name, m.kind, m.status, m.seats, m.region, m.detail,
                       machine.staff_caps_for(m.staff_caps, m.rental_caps, m.status, v_view, v_manage) AS caps
                  FROM machine.machines m
                 WHERE m.rental_caps = 0) c
         WHERE c.caps & 1 = 1
    ), '[]'::jsonb));
END;
$$;

DO $$
BEGIN
    IF has_function_privilege('anon', 'public.kbve_machine_list()', 'EXECUTE')
       OR has_function_privilege('service_role', 'public.kbve_machine_list()', 'EXECUTE')
       OR NOT has_function_privilege('authenticated', 'public.kbve_machine_list()', 'EXECUTE')
       OR has_function_privilege('authenticated', 'machine.staff_caps_for(integer, integer, text, boolean, boolean)', 'EXECUTE')
       OR has_function_privilege('service_role', 'machine.staff_caps_for(integer, integer, text, boolean, boolean)', 'EXECUTE')
       OR has_table_privilege('authenticated', 'machine.machines', 'SELECT')
       OR has_table_privilege('service_role', 'machine.machines', 'UPDATE') THEN
        RAISE EXCEPTION 'machine caps are reachable beyond the list and a service_role read';
    END IF;
END $$;

-- migrate:down

CREATE OR REPLACE FUNCTION public.kbve_machine_list()
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_uid    uuid := (SELECT auth.uid());
    v_view   boolean;
    v_manage boolean;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    v_view := authz.has_permission(v_uid, x'00000100'::int);
    v_manage := authz.has_permission(v_uid, x'00000200'::int);

    RETURN jsonb_build_object('machines', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
                   'slug', m.slug,
                   'name', m.name,
                   'kind', m.kind,
                   'status', m.status,
                   'seats', m.seats,
                   'region', m.region,
                   'detail', m.detail
               ) ORDER BY m.name, m.slug)
          FROM machine.machines m
         WHERE m.audience = 'staff'
           AND v_view
           AND (m.status = 'active' OR (m.status = 'maintenance' AND v_manage))
    ), '[]'::jsonb));
END;
$$;

DROP FUNCTION machine.staff_caps_for(integer, integer, text, boolean, boolean);

CREATE DOMAIN machine.audience AS text
    CHECK (VALUE IN ('staff', 'rental'));

ALTER TABLE machine.machines ADD COLUMN audience machine.audience NOT NULL DEFAULT 'staff';
UPDATE machine.machines SET audience = 'rental' WHERE rental_caps <> 0;

ALTER TABLE machine.machines
    DROP CONSTRAINT machines_caps_known,
    DROP CONSTRAINT machines_caps_listed,
    DROP CONSTRAINT machines_rental_is_a_rentals_vm,
    DROP CONSTRAINT machines_rental_holds_no_secrets,
    DROP CONSTRAINT machines_rental_one_seat,
    DROP CONSTRAINT machines_rental_never_ends_sessions,
    DROP CONSTRAINT machines_rental_screen_is_the_renters,
    DROP COLUMN staff_caps,
    DROP COLUMN rental_caps,
    ADD CONSTRAINT machines_rental_is_a_rentals_vm CHECK (
        (audience = 'rental') = (kind = 'kubevirt_vm' AND upstream_ref LIKE 'rentals/%')
    ),
    ADD CONSTRAINT machines_rental_holds_no_secrets CHECK (audience = 'staff' OR NOT holds_secrets),
    ADD CONSTRAINT machines_rental_one_seat CHECK (audience = 'staff' OR seats = 1);
