-- Companion test fixtures for 20261228020715_forgejo_staff_roster.
-- Run via: ./test-migration.sh 20261228020715_forgejo_staff_roster

-- SEED
INSERT INTO auth.users (id, email) VALUES
    ('f0000000-0000-4000-8000-000000000001', 'roster-staff@example.com'),
    ('f0000000-0000-4000-8000-000000000002', 'roster-none@example.com'),
    ('f0000000-0000-4000-8000-000000000003', 'roster-revoked@example.com')
ON CONFLICT DO NOTHING;
INSERT INTO profile.username (user_id, username) VALUES
    ('f0000000-0000-4000-8000-000000000001', 'roster-staff'),
    ('f0000000-0000-4000-8000-000000000002', 'roster-none'),
    ('f0000000-0000-4000-8000-000000000003', 'roster-revoked')
ON CONFLICT DO NOTHING;
INSERT INTO staff.members (user_id, permissions) VALUES
    ('f0000000-0000-4000-8000-000000000001', 1),
    ('f0000000-0000-4000-8000-000000000003', 0)
ON CONFLICT DO NOTHING;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    got text;
    r text;
BEGIN
    FOREACH r IN ARRAY ARRAY['anon', 'authenticated', 'service_role'] LOOP
        IF has_function_privilege(r, 'public.forgejo_staff_roster()', 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % may read the roster', r;
        END IF;
    END LOOP;
    IF has_table_privilege('forgejo', 'staff.members', 'SELECT') THEN
        RAISE EXCEPTION 'fail: forgejo reads staff.members itself';
    END IF;

    SET LOCAL ROLE forgejo;
    SELECT string_agg(username || '=' || user_id, ',') INTO got
      FROM public.forgejo_staff_roster() WHERE username LIKE 'roster-%';
    RESET ROLE;
    IF got IS DISTINCT FROM 'roster-staff=f0000000-0000-4000-8000-000000000001' THEN
        RAISE EXCEPTION 'fail: the roster holds %', got;
    END IF;
END $$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    IF to_regprocedure('public.forgejo_staff_roster()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the roster outlives its migration';
    END IF;
END $$;
