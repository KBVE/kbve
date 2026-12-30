-- Companion test fixtures for 20261214005536_machine_kasm_seed_and_list.
-- Run via: ./test-migration.sh 20261214005536_machine_kasm_seed_and_list
--
-- The claims under test: kasm-vpn is seeded as a staff Kasm workspace; the list
-- shows DASHBOARD_VIEW staff the active staff machines, DASHBOARD_MANAGE (and a
-- superadmin) also those in maintenance, nobody a retired or rental machine,
-- and a caller without the bit nothing; a card carries the MachineCard fields
-- and never an upstream or notes; anon, service_role and a caller with no
-- user are refused. After down the function and the seed are gone, the
-- phase 0 rows stay, and the guard is back on.

-- SEED

GRANT USAGE ON SCHEMA auth TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION auth.uid() TO anon, authenticated, service_role;
CREATE OR REPLACE FUNCTION auth.uid()
RETURNS UUID
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT NULLIF(
        COALESCE(
            current_setting('request.jwt.claim.sub', true),
            (NULLIF(current_setting('request.jwt.claims', true), '')::jsonb)->>'sub'
        ),
        ''
    )::UUID;
$$;

-- vic: DASHBOARD_VIEW. max: VIEW and MANAGE. sue: superadmin. pat: no bits.
INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-0000000003a1'),
       ('b0000000-0000-4000-8000-0000000003a2'),
       ('b0000000-0000-4000-8000-0000000003a3'),
       ('b0000000-0000-4000-8000-0000000003a4')
ON CONFLICT (id) DO NOTHING;

DELETE FROM staff.members
 WHERE user_id IN ('b0000000-0000-4000-8000-0000000003a1',
                   'b0000000-0000-4000-8000-0000000003a2',
                   'b0000000-0000-4000-8000-0000000003a3',
                   'b0000000-0000-4000-8000-0000000003a4');
INSERT INTO staff.members (user_id, permissions)
VALUES ('b0000000-0000-4000-8000-0000000003a1', 256),
       ('b0000000-0000-4000-8000-0000000003a2', 768),
       ('b0000000-0000-4000-8000-0000000003a3', 1073741824);

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM machine.machines
                    WHERE slug = 'kasm-vpn' AND kind = 'kasm_workspace' AND audience = 'staff'
                      AND status = 'active' AND upstream_ref = 'kasm/kasm-vpn' AND holds_secrets) THEN
        RAISE EXCEPTION 'fail: kasm-vpn is not seeded as a staff Kasm workspace';
    END IF;
    IF NOT (SELECT prosecdef AND proconfig @> ARRAY['search_path=""']
              FROM pg_proc WHERE oid = 'public.kbve_machine_list()'::regprocedure) THEN
        RAISE EXCEPTION 'fail: kbve_machine_list is not SECURITY DEFINER with an empty search_path';
    END IF;
END $$;

BEGIN;

INSERT INTO machine.machines (slug, name, kind, audience, status, upstream_ref, holds_secrets, notes)
VALUES ('mx-maint', 'mx-maint', 'kubevirt_vm', 'staff', 'maintenance', 'angelscript/mx-maint', true, 'secret-note'),
       ('mx-retired', 'mx-retired', 'kubevirt_vm', 'staff', 'retired', 'angelscript/mx-retired', true, 'secret-note'),
       ('mx-rent', 'mx-rent', 'kubevirt_vm', 'rental', 'active', 'rentals/mx-rent', false, 'secret-note');

CREATE FUNCTION pg_temp.slugs(r jsonb) RETURNS text[]
LANGUAGE sql AS $$
    SELECT COALESCE(array_agg(c->>'slug' ORDER BY c->>'slug'), '{}')
      FROM jsonb_array_elements(r->'machines') c
$$;

DO $$
DECLARE
    vic constant uuid := 'b0000000-0000-4000-8000-0000000003a1';
    mgr constant uuid := 'b0000000-0000-4000-8000-0000000003a2';
    sue constant uuid := 'b0000000-0000-4000-8000-0000000003a3';
    pat constant uuid := 'b0000000-0000-4000-8000-0000000003a4';
    staff_rows constant text[] := ARRAY['kasm-vpn', 'win-2-gmktec', 'windows-builder'];
    who uuid;
    r   jsonb;
    rs  jsonb[] := '{}';
BEGIN
    FOREACH who IN ARRAY ARRAY[vic, mgr, sue, pat] LOOP
        PERFORM set_config('request.jwt.claims',
                           json_build_object('sub', who, 'role', 'authenticated')::text, true);
        EXECUTE 'SET LOCAL ROLE authenticated';
        r := public.kbve_machine_list();
        EXECUTE 'RESET ROLE';
        rs := rs || r;
    END LOOP;

    IF pg_temp.slugs(rs[1]) <> staff_rows THEN
        RAISE EXCEPTION 'fail: DASHBOARD_VIEW lists %', pg_temp.slugs(rs[1]);
    END IF;
    IF pg_temp.slugs(rs[2]) <> ARRAY['kasm-vpn', 'mx-maint', 'win-2-gmktec', 'windows-builder'] THEN
        RAISE EXCEPTION 'fail: DASHBOARD_MANAGE lists %', pg_temp.slugs(rs[2]);
    END IF;
    IF pg_temp.slugs(rs[3]) <> ARRAY['kasm-vpn', 'mx-maint', 'win-2-gmktec', 'windows-builder'] THEN
        RAISE EXCEPTION 'fail: a superadmin lists %', pg_temp.slugs(rs[3]);
    END IF;
    IF rs[4] <> '{"machines": []}'::jsonb THEN
        RAISE EXCEPTION 'fail: a caller without DASHBOARD_VIEW got %', rs[4];
    END IF;

    IF EXISTS (SELECT 1 FROM jsonb_array_elements(rs[2]->'machines') c
                WHERE (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(c) k)
                      <> ARRAY['detail', 'kind', 'name', 'region', 'seats', 'slug', 'status']) THEN
        RAISE EXCEPTION 'fail: a card carries other than the MachineCard fields: %', rs[2];
    END IF;
    IF rs[2]::text ~ '(upstream|notes|secret-note|vibeshine-config|kasm/|angelscript/|rentals/)' THEN
        RAISE EXCEPTION 'fail: the list leaks an upstream or notes: %', rs[2];
    END IF;
    IF NOT rs[1]->'machines' @> '[{"slug": "kasm-vpn", "kind": "kasm_workspace", "status": "active", "seats": 1}]'
       OR NOT rs[1]->'machines' @> '[{"slug": "win-2-gmktec", "kind": "vibeshine_host", "detail": "Windows · GMKtec M6 · Vibeshine", "region": null}]' THEN
        RAISE EXCEPTION 'fail: the cards are not the rows: %', rs[1];
    END IF;
END $$;

-- Each caller must be refused with the named error.
CREATE FUNCTION pg_temp.refused(p_role text, p_sub text, p_state text, p_what text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', p_sub, 'role', p_role)::text, true);
    BEGIN
        EXECUTE format('SET LOCAL ROLE %I', p_role);
        PERFORM public.kbve_machine_list();
    EXCEPTION WHEN OTHERS THEN
        EXECUTE 'RESET ROLE';
        IF SQLSTATE = p_state THEN
            RETURN;
        END IF;
        RAISE EXCEPTION 'fail: % failed with % (%), want %', p_what, SQLSTATE, SQLERRM, p_state;
    END;
    EXECUTE 'RESET ROLE';
    RAISE EXCEPTION 'fail: % was allowed', p_what;
END;
$$;

DO $$
BEGIN
    PERFORM pg_temp.refused('anon', NULL, '42501', 'anon listing machines');
    PERFORM pg_temp.refused('service_role', NULL, '42501', 'service_role listing machines');
    PERFORM pg_temp.refused('authenticated', NULL, '28000', 'a caller with no user listing machines');
END $$;

ROLLBACK;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('public.kbve_machine_list()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: kbve_machine_list survived down';
    END IF;
    IF EXISTS (SELECT 1 FROM machine.machines WHERE slug = 'kasm-vpn') THEN
        RAISE EXCEPTION 'fail: the kasm-vpn seed survived down';
    END IF;
    IF (SELECT count(*) FROM machine.machines WHERE slug IN ('win-2-gmktec', 'windows-builder')) <> 2 THEN
        RAISE EXCEPTION 'fail: down took the phase 0 rows';
    END IF;
    IF (SELECT tgenabled FROM pg_trigger
         WHERE tgrelid = 'machine.machines'::regclass AND tgname = 'machines_guard') <> 'O' THEN
        RAISE EXCEPTION 'fail: the guard is not back on after down';
    END IF;
END $$;
