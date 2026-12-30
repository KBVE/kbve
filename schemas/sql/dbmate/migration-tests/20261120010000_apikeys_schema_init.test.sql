-- Companion test fixtures for 20261120010000_apikeys_schema_init.
-- Run via: ./test-migration.sh 20261120010000_apikeys_schema_init
--
-- The claims under test: a key reads its owner's mail and nobody else's, only
-- with the scope it carries, and not after it is revoked; a session still
-- wins over a key; a key cannot make keys; and the key table is unreadable
-- from every API role.

-- SEED

-- Same local auth.uid() patch as 20260914120000's test, so it reads
-- request.jwt.claims as prod's PostgREST sets it.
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

DELETE FROM mail.messages
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000051',
                   'b0000000-0000-4000-8000-000000000052');

INSERT INTO auth.users (id)
VALUES
    ('b0000000-0000-4000-8000-000000000051'),
    ('b0000000-0000-4000-8000-000000000052')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES
    ('b0000000-0000-4000-8000-000000000051', 'keytest-kai'),
    ('b0000000-0000-4000-8000-000000000052', 'keytest-lou')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, message_id, received_at)
VALUES
    ('e0000000-0000-4000-8000-000000000051',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'in', 'friend@example.com', 'kai@herbmail.com',
     'kais mail', 'hers', '<k1@example.com>', now() - interval '2 hours'),
    ('e0000000-0000-4000-8000-000000000052',
     'b0000000-0000-4000-8000-000000000052', 'smtp', 'in', 'friend@example.com', 'lou@herbmail.com',
     'lous mail', 'his', '<l1@example.com>', now() - interval '2 hours');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    kai   constant uuid := 'b0000000-0000-4000-8000-000000000051';
    lou   constant uuid := 'b0000000-0000-4000-8000-000000000052';
    r     jsonb;
    made  jsonb;
    rkey  text;
    skey  text;
    ok    boolean;
BEGIN
    -- 1. Kai, by session, makes a read key and a send-only key. The key is
    --    returned once and only its hash is stored.
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', kai, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    made := public.kbve_api_key_create('agent', ARRAY['mail:read']);
    rkey := made ->> 'key';
    IF rkey !~ '^kbve_[0-9a-f]{8}_[A-Za-z0-9_-]{32}$' THEN
        RAISE EXCEPTION 'fail: unexpected key shape %', rkey;
    END IF;
    skey := public.kbve_api_key_create('sender', ARRAY['mail:send']) ->> 'key';

    r := public.kbve_api_key_list();
    IF jsonb_array_length(r) <> 2 OR r::text LIKE '%' || rkey || '%' OR r::text LIKE '%key_hash%' THEN
        RAISE EXCEPTION 'fail: list should show two keys and no secret, got %', r;
    END IF;

    -- 2. A key cannot make keys: management needs a session.
    PERFORM set_config('request.jwt.claims', '', true);
    EXECUTE 'RESET ROLE';
    EXECUTE 'SET LOCAL ROLE anon';
    PERFORM set_config('request.headers', json_build_object('x-kbve-key', rkey)::text, true);
    BEGIN
        PERFORM public.kbve_api_key_create('nope', ARRAY['mail:read']);
        RAISE EXCEPTION 'fail: anon with a key made a key';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;

    -- 3. As anon with Kai's read key: Kai's mail, and only Kai's.
    r := public.herbmail_inbox_list();
    IF jsonb_array_length(r) <> 1 OR r -> 0 ->> 'subject' <> 'kais mail' THEN
        RAISE EXCEPTION 'fail: key should read exactly kais row, got %', r;
    END IF;
    IF public.herbmail_message_get('e0000000-0000-4000-8000-000000000052') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: kais key read lous message';
    END IF;
    r := public.kbve_api_key_resolve('mail:read');
    IF (r ->> 'user_id')::uuid <> kai THEN
        RAISE EXCEPTION 'fail: resolve should name kai, got %', r;
    END IF;

    -- 4. The send-only key cannot read.
    PERFORM set_config('request.headers', json_build_object('x-kbve-key', skey)::text, true);
    ok := false;
    BEGIN
        PERFORM public.herbmail_inbox_list();
    EXCEPTION WHEN insufficient_privilege THEN ok := true;
    END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: a mail:send key read the inbox'; END IF;

    -- 5. No key, or a made-up one, is a 401.
    PERFORM set_config('request.headers', '{}', true);
    ok := false;
    BEGIN PERFORM public.herbmail_inbox_list();
    EXCEPTION WHEN invalid_authorization_specification THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: no key should be 28000'; END IF;

    PERFORM set_config('request.headers', json_build_object('x-kbve-key', 'kbve_00000000_' || repeat('A', 32))::text, true);
    ok := false;
    BEGIN PERFORM public.herbmail_inbox_list();
    EXCEPTION WHEN invalid_authorization_specification THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: an unknown key should be 28000'; END IF;

    -- 6. The table itself is out of reach of every API role.
    ok := false;
    BEGIN PERFORM 1 FROM apikeys.keys;
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: anon read apikeys.keys'; END IF;

    -- 7. A session wins over a key: Lou's session with Kai's key reads Lou's.
    EXECUTE 'RESET ROLE';
    EXECUTE 'SET LOCAL ROLE authenticated';
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', lou, 'role', 'authenticated')::text, true);
    PERFORM set_config('request.headers', json_build_object('x-kbve-key', rkey)::text, true);
    r := public.herbmail_inbox_list();
    IF r -> 0 ->> 'subject' <> 'lous mail' THEN
        RAISE EXCEPTION 'fail: session should win over key, got %', r;
    END IF;

    -- 8. Lou cannot revoke Kai's key; Kai can, and then it stops working.
    IF public.kbve_api_key_revoke((made ->> 'id')::uuid) THEN
        RAISE EXCEPTION 'fail: lou revoked kais key';
    END IF;
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', kai, 'role', 'authenticated')::text, true);
    IF NOT public.kbve_api_key_revoke((made ->> 'id')::uuid) THEN
        RAISE EXCEPTION 'fail: kai could not revoke her key';
    END IF;
    EXECUTE 'RESET ROLE';
    EXECUTE 'SET LOCAL ROLE anon';
    PERFORM set_config('request.jwt.claims', '', true);
    ok := false;
    BEGIN PERFORM public.herbmail_inbox_list();
    EXCEPTION WHEN invalid_authorization_specification THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: a revoked key still read'; END IF;

    EXECUTE 'RESET ROLE';
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'apikeys') THEN
        RAISE EXCEPTION 'fail: apikeys schema survived rollback';
    END IF;
    IF has_function_privilege('anon', 'public.herbmail_inbox_list(integer, timestamptz, uuid, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: anon kept EXECUTE on herbmail_inbox_list after rollback';
    END IF;
    IF NOT has_function_privilege('authenticated', 'public.herbmail_inbox_list(integer, timestamptz, uuid, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated lost EXECUTE on herbmail_inbox_list after rollback';
    END IF;
END
$$;
