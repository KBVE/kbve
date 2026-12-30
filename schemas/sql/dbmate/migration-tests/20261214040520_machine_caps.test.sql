-- Companion test fixtures for 20261214040520_machine_caps.
-- Run via: ./test-migration.sh 20261214040520_machine_caps
--
-- The claims under test: every seeded row carries its marked masks and the
-- audience column and domain are gone; a row must state both masks; a mask
-- holds only known bits and LIST; only a one-seat rentals VM with no secrets
-- may carry rental bits, never END_SESSIONS, and staff on it get no screen;
-- the boxes that hold secrets can never be marked rentable; the list gives
-- View staff the 0x1f bits of active machines, Manage staff every bit and
-- maintenance machines, a caller without the bit nothing, and never a rental,
-- retired or LIST-less machine, an upstream or notes; nobody but the list
-- may run the helper. After down audience is back as it was.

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
VALUES ('b0000000-0000-4000-8000-0000000004a1'),
       ('b0000000-0000-4000-8000-0000000004a2'),
       ('b0000000-0000-4000-8000-0000000004a3'),
       ('b0000000-0000-4000-8000-0000000004a4')
ON CONFLICT (id) DO NOTHING;

DELETE FROM staff.members
 WHERE user_id IN ('b0000000-0000-4000-8000-0000000004a1',
                   'b0000000-0000-4000-8000-0000000004a2',
                   'b0000000-0000-4000-8000-0000000004a3',
                   'b0000000-0000-4000-8000-0000000004a4');
INSERT INTO staff.members (user_id, permissions)
VALUES ('b0000000-0000-4000-8000-0000000004a1', 256),
       ('b0000000-0000-4000-8000-0000000004a2', 768),
       ('b0000000-0000-4000-8000-0000000004a3', 1073741824);

-- A rental row made before up, to be carried over as rentable.
INSERT INTO machine.machines (slug, name, kind, audience, status, upstream_ref, holds_secrets)
VALUES ('mx-old-rent', 'mx-old-rent', 'kubevirt_vm', 'rental', 'active', 'rentals/mx-old-rent', false)
ON CONFLICT (slug) DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF (SELECT array_agg(slug || '=' || staff_caps || '/' || rental_caps ORDER BY slug)
          FROM machine.machines)
       <> ARRAY['kasm-vpn=95/0', 'mx-old-rent=0/31', 'win-2-gmktec=223/0', 'windows-builder=71/0'] THEN
        RAISE EXCEPTION 'fail: the rows are not marked as planned: %',
            (SELECT array_agg(slug || '=' || staff_caps || '/' || rental_caps ORDER BY slug) FROM machine.machines);
    END IF;
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'machine' AND table_name = 'machines' AND column_name = 'audience')
       OR to_regtype('machine.audience') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: audience survived up';
    END IF;
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'machine' AND table_name = 'machines'
                  AND column_name IN ('staff_caps', 'rental_caps') AND column_default IS NOT NULL) THEN
        RAISE EXCEPTION 'fail: a mask has a default, so a row can be added unmarked';
    END IF;
END $$;

BEGIN;

-- Each statement must fail with the named state.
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
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'angelscript/mx-a')$q$,
        '23502', 'a row with no masks');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'angelscript/mx-a', 256 | 3, 0)$q$,
        '23514', 'a staff mask with an unknown bit');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'angelscript/mx-a', -1, 0)$q$,
        '23514', 'a negative staff mask');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'angelscript/mx-a', 2, 0)$q$,
        '23514', 'a staff mask without LIST');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, holds_secrets, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'rentals/mx-a', false, 0, 2)$q$,
        '23514', 'a rental mask without LIST');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, holds_secrets, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'angelscript/mx-a', false, 3, 3)$q$,
        '23514', 'rental bits outside rentals/');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, holds_secrets, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'rentals/mx-a', false, 3, 0)$q$,
        '23514', 'a rentals VM with no rental bits');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, holds_secrets, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'rentals/mx-a', true, 0, 3)$q$,
        '23514', 'a rentable VM that holds secrets');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, holds_secrets, seats, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'rentals/mx-a', false, 2, 0, 3)$q$,
        '23514', 'a rentable VM with two seats');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, holds_secrets, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'rentals/mx-a', false, 0, 1 | 128)$q$,
        '23514', 'a renter who may end sessions');
    PERFORM pg_temp.refused($q$INSERT INTO machine.machines (slug, name, kind, upstream_ref, holds_secrets, staff_caps, rental_caps) VALUES ('mx-a', 'mx-a', 'kubevirt_vm', 'rentals/mx-a', false, 1 | 2, 3)$q$,
        '23514', 'staff watching a renter''s screen');
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET rental_caps = 3 WHERE slug = 'win-2-gmktec'$q$,
        '23514', 'marking the gmktec rentable');
    PERFORM pg_temp.refused($q$UPDATE machine.machines SET rental_caps = 3, holds_secrets = false WHERE slug = 'windows-builder'$q$,
        '23514', 'marking windows-builder rentable by clearing its flag');
END $$;

-- A rentals VM marked for staff Manage only, and machines the list must skip.
INSERT INTO machine.machines (slug, name, kind, status, upstream_ref, holds_secrets, staff_caps, rental_caps, notes)
VALUES ('mx-rent', 'mx-rent', 'kubevirt_vm', 'active', 'rentals/mx-rent', false, 1 | 64 | 128, 31, 'secret-note'),
       ('mx-maint', 'mx-maint', 'kubevirt_vm', 'maintenance', 'angelscript/mx-maint', true, 255, 0, 'secret-note'),
       ('mx-retired', 'mx-retired', 'kubevirt_vm', 'retired', 'angelscript/mx-retired', true, 255, 0, 'secret-note'),
       ('mx-hidden', 'mx-hidden', 'kubevirt_vm', 'active', 'angelscript/mx-hidden', true, 0, 0, 'secret-note');

CREATE FUNCTION pg_temp.caps(r jsonb) RETURNS text[]
LANGUAGE sql AS $$
    SELECT COALESCE(array_agg((c->>'slug') || '=' || (c->>'caps') ORDER BY c->>'slug'), '{}')
      FROM jsonb_array_elements(r->'machines') c
$$;

DO $$
DECLARE
    vic constant uuid := 'b0000000-0000-4000-8000-0000000004a1';
    mgr constant uuid := 'b0000000-0000-4000-8000-0000000004a2';
    sue constant uuid := 'b0000000-0000-4000-8000-0000000004a3';
    pat constant uuid := 'b0000000-0000-4000-8000-0000000004a4';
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

    IF pg_temp.caps(rs[1]) <> ARRAY['kasm-vpn=31', 'win-2-gmktec=31', 'windows-builder=7'] THEN
        RAISE EXCEPTION 'fail: DASHBOARD_VIEW holds %', pg_temp.caps(rs[1]);
    END IF;
    IF pg_temp.caps(rs[2]) <> ARRAY['kasm-vpn=95', 'mx-maint=255', 'win-2-gmktec=223', 'windows-builder=71'] THEN
        RAISE EXCEPTION 'fail: DASHBOARD_MANAGE holds %', pg_temp.caps(rs[2]);
    END IF;
    IF pg_temp.caps(rs[3]) <> pg_temp.caps(rs[2]) THEN
        RAISE EXCEPTION 'fail: a superadmin holds %', pg_temp.caps(rs[3]);
    END IF;
    IF rs[4] <> '{"machines": []}'::jsonb THEN
        RAISE EXCEPTION 'fail: a caller without DASHBOARD_VIEW got %', rs[4];
    END IF;

    IF EXISTS (SELECT 1 FROM jsonb_array_elements(rs[2]->'machines') c
                WHERE (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(c) k)
                      <> ARRAY['caps', 'detail', 'kind', 'name', 'region', 'seats', 'slug', 'status']) THEN
        RAISE EXCEPTION 'fail: a card carries other than the MachineCard fields: %', rs[2];
    END IF;
    IF rs[2]::text ~ '(upstream|notes|secret-note|vibeshine-config|kasm/|angelscript/|rentals/|staff_caps|rental_caps)' THEN
        RAISE EXCEPTION 'fail: the list leaks an upstream, notes or a raw mask: %', rs[2];
    END IF;
END $$;

DO $$
BEGIN
    IF machine.staff_caps_for(1 | 64 | 128, 31, 'active', true, false) <> 0
       OR machine.staff_caps_for(1 | 64 | 128, 31, 'active', true, true) <> 1 | 64 | 128
       OR machine.staff_caps_for(255, 0, 'active', false, true) <> 0
       OR machine.staff_caps_for(255, 0, 'retired', true, true) <> 0 THEN
        RAISE EXCEPTION 'fail: staff_caps_for gives View a rental, Manage less than its mask, or a retired machine bits';
    END IF;
    IF has_function_privilege('authenticated', 'machine.staff_caps_for(integer, integer, text, boolean, boolean)', 'EXECUTE')
       OR has_function_privilege('service_role', 'machine.staff_caps_for(integer, integer, text, boolean, boolean)', 'EXECUTE')
       OR has_function_privilege('anon', 'machine.staff_caps_for(integer, integer, text, boolean, boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: staff_caps_for runs outside the list';
    END IF;
END $$;

ROLLBACK;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'machine' AND table_name = 'machines'
                  AND column_name IN ('staff_caps', 'rental_caps'))
       OR to_regprocedure('machine.staff_caps_for(integer, integer, text, boolean, boolean)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the masks survived down';
    END IF;
    IF (SELECT array_agg(slug || '=' || audience ORDER BY slug) FROM machine.machines)
       <> ARRAY['kasm-vpn=staff', 'mx-old-rent=rental', 'win-2-gmktec=staff', 'windows-builder=staff'] THEN
        RAISE EXCEPTION 'fail: audience is not back as it was: %',
            (SELECT array_agg(slug || '=' || audience ORDER BY slug) FROM machine.machines);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                    WHERE conrelid = 'machine.machines'::regclass AND conname = 'machines_rental_holds_no_secrets'
                      AND pg_get_constraintdef(oid) LIKE '%audience%') THEN
        RAISE EXCEPTION 'fail: the audience checks are not back';
    END IF;
    IF (SELECT tgenabled FROM pg_trigger
         WHERE tgrelid = 'machine.machines'::regclass AND tgname = 'machines_guard') <> 'O' THEN
        RAISE EXCEPTION 'fail: the guard is not on after down';
    END IF;
END $$;
