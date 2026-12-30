-- Companion test fixtures for 20261126194127_apikeys_ops_read_scope.
-- Run via: ./test-migration.sh 20261126194127_apikeys_ops_read_scope
--
-- The claims under test: only DASHBOARD_VIEW staff (or a superadmin) make an
-- ops:read key; a key stops resolving ops:read the moment its owner loses
-- DASHBOARD_VIEW; a session asks the same of apikeys.caller; and after
-- rollback ops:read is refused everywhere while a key holding it still reads
-- mail and can still be revoked.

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

-- sam: DASHBOARD_VIEW staff. pat: no staff bits. sue: superadmin only.
DELETE FROM apikeys.keys
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000061',
                   'b0000000-0000-4000-8000-000000000062',
                   'b0000000-0000-4000-8000-000000000063');
DELETE FROM staff.members
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000061',
                   'b0000000-0000-4000-8000-000000000062',
                   'b0000000-0000-4000-8000-000000000063');

INSERT INTO auth.users (id)
VALUES
    ('b0000000-0000-4000-8000-000000000061'),
    ('b0000000-0000-4000-8000-000000000062'),
    ('b0000000-0000-4000-8000-000000000063')
ON CONFLICT (id) DO NOTHING;

INSERT INTO staff.members (user_id, permissions)
VALUES
    ('b0000000-0000-4000-8000-000000000061', 256),
    ('b0000000-0000-4000-8000-000000000063', 1073741824);

-- A key of sam's, known by its text so the rollback asserts can use it.
INSERT INTO apikeys.keys (id, user_id, name, key_id, key_hash, scopes)
VALUES ('c0000000-0000-4000-8000-000000000061',
        'b0000000-0000-4000-8000-000000000061', 'seeded', '0a0a0a0a',
        apikeys.hash('kbve_0a0a0a0a_' || repeat('B', 32)),
        ARRAY['mail:read']);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    sam  constant uuid := 'b0000000-0000-4000-8000-000000000061';
    pat  constant uuid := 'b0000000-0000-4000-8000-000000000062';
    sue  constant uuid := 'b0000000-0000-4000-8000-000000000063';
    okey text;
    r    jsonb;
    ok   boolean;
BEGIN
    -- 1. Pat has no staff bits: no ops:read key, alone or beside mail scopes.
    EXECUTE 'SET LOCAL ROLE authenticated';
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', pat, 'role', 'authenticated')::text, true);
    ok := false;
    BEGIN PERFORM public.kbve_api_key_create('ops', ARRAY['mail:read', 'ops:read']);
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: pat made an ops:read key'; END IF;
    PERFORM public.kbve_api_key_create('mail only', ARRAY['mail:read']);

    -- 2. Sam (DASHBOARD_VIEW) and Sue (superadmin) can.
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', sam, 'role', 'authenticated')::text, true);
    okey := public.kbve_api_key_create('ops', ARRAY['ops:read']) ->> 'key';
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', sue, 'role', 'authenticated')::text, true);
    PERFORM public.kbve_api_key_create('ops', ARRAY['ops:read']);

    -- 3. Sam's key resolves ops:read to Sam; a NULL scope resolves nothing.
    PERFORM set_config('request.jwt.claims', '', true);
    EXECUTE 'RESET ROLE';
    EXECUTE 'SET LOCAL ROLE anon';
    PERFORM set_config('request.headers', json_build_object('x-kbve-key', okey)::text, true);
    r := public.kbve_api_key_resolve('ops:read');
    IF (r ->> 'user_id')::uuid <> sam THEN
        RAISE EXCEPTION 'fail: ops key should resolve to sam, got %', r;
    END IF;
    ok := false;
    BEGIN PERFORM public.kbve_api_key_resolve(NULL);
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: a NULL scope resolved'; END IF;

    -- 4. Demoted, Sam's key stops resolving ops:read; restored, it resolves again.
    EXECUTE 'RESET ROLE';
    UPDATE staff.members SET permissions = 0 WHERE user_id = sam;
    EXECUTE 'SET LOCAL ROLE anon';
    ok := false;
    BEGIN PERFORM public.kbve_api_key_resolve('ops:read');
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: a demoted owner''s key resolved ops:read'; END IF;
    EXECUTE 'RESET ROLE';
    UPDATE staff.members SET permissions = 256 WHERE user_id = sam;

    -- 5. By session, caller('ops:read') is Sam's and not Pat's.
    PERFORM set_config('request.headers', '{}', true);
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', sam, 'role', 'authenticated')::text, true);
    IF apikeys.caller('ops:read') <> sam THEN
        RAISE EXCEPTION 'fail: caller(ops:read) should be sam';
    END IF;
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', pat, 'role', 'authenticated')::text, true);
    ok := false;
    BEGIN PERFORM apikeys.caller('ops:read');
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: pat''s session passed caller(ops:read)'; END IF;
    IF apikeys.caller('mail:read') <> pat THEN
        RAISE EXCEPTION 'fail: caller(mail:read) by session should be pat';
    END IF;
    PERFORM set_config('request.jwt.claims', '', true);

    -- 6. The seeded key takes ops:read on beside mail:read, for the rollback asserts.
    UPDATE apikeys.keys SET scopes = ARRAY['mail:read', 'ops:read']
     WHERE id = 'c0000000-0000-4000-8000-000000000061';
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    sam  constant uuid := 'b0000000-0000-4000-8000-000000000061';
    skey constant text := 'kbve_0a0a0a0a_' || repeat('B', 32);
    r    jsonb;
    ok   boolean;
BEGIN
    -- 1. Rows are untouched.
    IF (SELECT scopes FROM apikeys.keys WHERE id = 'c0000000-0000-4000-8000-000000000061')
       <> ARRAY['mail:read', 'ops:read'] THEN
        RAISE EXCEPTION 'fail: rollback rewrote a key''s scopes';
    END IF;

    -- 2. The key still reads mail, and no longer resolves ops:read.
    EXECUTE 'SET LOCAL ROLE anon';
    PERFORM set_config('request.headers', json_build_object('x-kbve-key', skey)::text, true);
    r := public.kbve_api_key_resolve('mail:read');
    IF (r ->> 'user_id')::uuid <> sam THEN
        RAISE EXCEPTION 'fail: after rollback the key should still resolve mail:read, got %', r;
    END IF;
    ok := false;
    BEGIN PERFORM public.kbve_api_key_resolve('ops:read');
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: ops:read resolved after rollback'; END IF;

    -- 3. Not by session either, and no new ops:read key, even for staff.
    EXECUTE 'RESET ROLE';
    PERFORM set_config('request.headers', '{}', true);
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', sam, 'role', 'authenticated')::text, true);
    ok := false;
    BEGIN PERFORM apikeys.caller('ops:read');
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: caller(ops:read) passed after rollback'; END IF;
    EXECUTE 'SET LOCAL ROLE authenticated';
    ok := false;
    BEGIN PERFORM public.kbve_api_key_create('ops', ARRAY['ops:read']);
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: an ops:read key was made after rollback'; END IF;

    -- 4. Its owner can still revoke it.
    IF NOT public.kbve_api_key_revoke('c0000000-0000-4000-8000-000000000061') THEN
        RAISE EXCEPTION 'fail: an ops:read key could not be revoked after rollback';
    END IF;
    EXECUTE 'RESET ROLE';
END
$$;
