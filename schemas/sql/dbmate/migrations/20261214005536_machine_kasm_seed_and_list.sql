-- migrate:up

-- The one Kasm workspace the dashboard lists (kube/kasm/manifests/deployment.yaml),
-- and the list the web reads the inventory through. Plan:
-- docs/plans/vm-flow/machine-inventory.md, phase 1.

INSERT INTO machine.machines (slug, name, kind, audience, status, upstream_ref, seats, holds_secrets, detail)
VALUES ('kasm-vpn', 'kasm-vpn', 'kasm_workspace', 'staff', 'active', 'kasm/kasm-vpn', 1, true,
        'Void Linux · Kasm · VPN egress');

-- kbve.vm.v1.MachineList. Staff machines need DASHBOARD_VIEW (0x100), and
-- those in maintenance DASHBOARD_MANAGE (0x200); retired ones are never listed.
-- Rental machines join once leases exist (phase 4). Never upstream_ref or notes.
CREATE FUNCTION public.kbve_machine_list()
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

ALTER FUNCTION public.kbve_machine_list() OWNER TO postgres;
REVOKE ALL ON FUNCTION public.kbve_machine_list() FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_machine_list() TO authenticated;

DO $$
BEGIN
    IF has_function_privilege('anon', 'public.kbve_machine_list()', 'EXECUTE')
       OR has_function_privilege('service_role', 'public.kbve_machine_list()', 'EXECUTE')
       OR NOT has_function_privilege('authenticated', 'public.kbve_machine_list()', 'EXECUTE')
       OR has_table_privilege('authenticated', 'machine.machines', 'SELECT') THEN
        RAISE EXCEPTION 'kbve_machine_list is reachable beyond authenticated, or the table is';
    END IF;
END $$;

-- migrate:down

DROP FUNCTION IF EXISTS public.kbve_machine_list();

-- The guard refuses deletes; the seed is the one row this migration may take back.
ALTER TABLE machine.machines DISABLE TRIGGER machines_guard;
DELETE FROM machine.machines WHERE slug = 'kasm-vpn' AND upstream_ref = 'kasm/kasm-vpn';
ALTER TABLE machine.machines ENABLE TRIGGER machines_guard;
