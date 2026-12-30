-- Companion test fixtures for 20261216111035_apikeys_ops_run_scope.
-- Run via: ./test-migration.sh 20261216111035_apikeys_ops_run_scope
--
-- The claims under test: only DASHBOARD_MANAGE staff (or a superadmin) make an
-- ops:run key, DASHBOARD_VIEW alone is not enough; the key stops resolving
-- ops:run when its owner loses DASHBOARD_MANAGE; a session asks the same of
-- apikeys.caller; after rollback a key holding ops:run is revoked with its
-- scopes kept and no new one can be made.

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

-- max: DASHBOARD_VIEW | DASHBOARD_MANAGE. val: DASHBOARD_VIEW only.
DELETE FROM apikeys.keys
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000071',
                   'b0000000-0000-4000-8000-000000000072');
DELETE FROM staff.members
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000071',
                   'b0000000-0000-4000-8000-000000000072');

INSERT INTO auth.users (id)
VALUES
    ('b0000000-0000-4000-8000-000000000071'),
    ('b0000000-0000-4000-8000-000000000072')
ON CONFLICT (id) DO NOTHING;

INSERT INTO staff.members (user_id, permissions)
VALUES
    ('b0000000-0000-4000-8000-000000000071', 768),
    ('b0000000-0000-4000-8000-000000000072', 256);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    max  constant uuid := 'b0000000-0000-4000-8000-000000000071';
    val  constant uuid := 'b0000000-0000-4000-8000-000000000072';
    rkey text;
    r    jsonb;
    ok   boolean;
BEGIN
    -- 1. Val views the dashboard but does not manage it: no ops:run key.
    EXECUTE 'SET LOCAL ROLE authenticated';
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', val, 'role', 'authenticated')::text, true);
    ok := false;
    BEGIN PERFORM public.kbve_api_key_create('run', ARRAY['ops:read', 'ops:run']);
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: a view-only owner made an ops:run key'; END IF;
    PERFORM public.kbve_api_key_create('read', ARRAY['ops:read']);

    -- 2. Max can.
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', max, 'role', 'authenticated')::text, true);
    rkey := public.kbve_api_key_create('run', ARRAY['ops:run']) ->> 'key';

    -- 3. It resolves ops:run to max, and not ops:read, which it lacks.
    PERFORM set_config('request.jwt.claims', '', true);
    EXECUTE 'RESET ROLE';
    EXECUTE 'SET LOCAL ROLE anon';
    PERFORM set_config('request.headers', json_build_object('x-kbve-key', rkey)::text, true);
    r := public.kbve_api_key_resolve('ops:run');
    IF (r ->> 'user_id')::uuid <> max THEN
        RAISE EXCEPTION 'fail: the run key should resolve to max, got %', r;
    END IF;
    ok := false;
    BEGIN PERFORM public.kbve_api_key_resolve('ops:read');
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: a run-only key resolved ops:read'; END IF;

    -- 4. Down to view only, max's key stops resolving ops:run.
    EXECUTE 'RESET ROLE';
    UPDATE staff.members SET permissions = 256 WHERE user_id = max;
    EXECUTE 'SET LOCAL ROLE anon';
    ok := false;
    BEGIN PERFORM public.kbve_api_key_resolve('ops:run');
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: a key resolved ops:run for an owner without manage'; END IF;
    EXECUTE 'RESET ROLE';
    UPDATE staff.members SET permissions = 768 WHERE user_id = max;

    -- 5. By session, caller('ops:run') is max's and not val's.
    PERFORM set_config('request.headers', '{}', true);
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', max, 'role', 'authenticated')::text, true);
    IF apikeys.caller('ops:run') <> max THEN
        RAISE EXCEPTION 'fail: caller(ops:run) should be max';
    END IF;
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', val, 'role', 'authenticated')::text, true);
    ok := false;
    BEGIN PERFORM apikeys.caller('ops:run');
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: val''s session passed caller(ops:run)'; END IF;
    IF apikeys.caller('ops:read') <> val THEN
        RAISE EXCEPTION 'fail: caller(ops:read) should still be val';
    END IF;
    PERFORM set_config('request.jwt.claims', '', true);
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    max constant uuid := 'b0000000-0000-4000-8000-000000000071';
    val constant uuid := 'b0000000-0000-4000-8000-000000000072';
    ok  boolean;
BEGIN
    -- 1. Max's run key is revoked with its scopes kept; val's read key is live.
    IF NOT EXISTS (SELECT 1 FROM apikeys.keys
                    WHERE user_id = max AND name = 'run' AND revoked_at IS NOT NULL
                      AND scopes = ARRAY['ops:run']) THEN
        RAISE EXCEPTION 'fail: the run key should be revoked with its scopes kept';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM apikeys.keys
                    WHERE user_id = val AND name = 'read' AND revoked_at IS NULL) THEN
        RAISE EXCEPTION 'fail: an ops:read key was revoked on down';
    END IF;

    -- 2. No new ops:run key, even for max.
    EXECUTE 'SET LOCAL ROLE authenticated';
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', max, 'role', 'authenticated')::text, true);
    ok := false;
    BEGIN PERFORM public.kbve_api_key_create('late', ARRAY['ops:run']);
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: an ops:run key was made after rollback'; END IF;
    EXECUTE 'RESET ROLE';
END
$$;
