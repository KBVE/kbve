-- Mirror of dbmate/migrations/20261214005536_machine_kasm_seed_and_list.sql and
-- 20261214040520_machine_caps.sql (up), without the kasm-vpn row.
-- Depends on: machine_core.sql, authz (has_permission).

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

ALTER FUNCTION public.kbve_machine_list() OWNER TO postgres;
REVOKE ALL ON FUNCTION public.kbve_machine_list() FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_machine_list() TO authenticated;
