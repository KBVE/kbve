-- Companion test fixtures for 20261126201125_apikeys_service_scopes.
-- Run via: ./test-migration.sh 20261126201125_apikeys_service_scopes
--
-- The claims under test: after up a key can be made with the forum, wallet and
-- profile scopes but not with an unknown one, and a mail key is untouched;
-- after down every key holding a new scope is revoked with its scopes kept,
-- and a mail-only key stays live.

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

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000061')
ON CONFLICT (id) DO NOTHING;

DELETE FROM apikeys.keys WHERE user_id = 'b0000000-0000-4000-8000-000000000061';

INSERT INTO apikeys.keys (user_id, name, key_id, key_hash, scopes)
VALUES ('b0000000-0000-4000-8000-000000000061', 'mail only', 'a0000061',
        repeat('a', 64), ARRAY['mail:read', 'mail:send']);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    me constant uuid := 'b0000000-0000-4000-8000-000000000061';
    refused boolean := false;
BEGIN
    IF (SELECT scopes FROM apikeys.keys WHERE key_id = 'a0000061')
       <> ARRAY['mail:read', 'mail:send'] THEN
        RAISE EXCEPTION 'fail: the mail key changed on up';
    END IF;

    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', me, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    PERFORM public.kbve_api_key_create('forum agent', ARRAY['forum:write']);
    PERFORM public.kbve_api_key_create('everything', ARRAY['mail:read', 'forum:write', 'wallet:read', 'profile:read']);
    BEGIN
        PERFORM public.kbve_api_key_create('spender', ARRAY['wallet:spend']);
    EXCEPTION WHEN check_violation THEN
        refused := true;
    END;
    EXECUTE 'RESET ROLE';
    IF NOT refused THEN
        RAISE EXCEPTION 'fail: a key was made with an unknown scope';
    END IF;
    IF (SELECT count(*) FROM apikeys.keys WHERE user_id = me AND revoked_at IS NULL) <> 3 THEN
        RAISE EXCEPTION 'fail: expected 3 live keys after up';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    me constant uuid := 'b0000000-0000-4000-8000-000000000061';
    refused boolean := false;
BEGIN
    IF (SELECT count(*) FROM apikeys.keys WHERE user_id = me) <> 3 THEN
        RAISE EXCEPTION 'fail: expected the 3 keys from up to still exist after down';
    END IF;
    IF EXISTS (SELECT 1 FROM apikeys.keys
                WHERE user_id = me AND revoked_at IS NULL
                  AND scopes && ARRAY['forum:write', 'wallet:read', 'profile:read']::text[]) THEN
        RAISE EXCEPTION 'fail: a key holding a withdrawn scope is still live after down';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM apikeys.keys
                    WHERE user_id = me AND name = 'everything' AND revoked_at IS NOT NULL
                      AND scopes = ARRAY['forum:write', 'mail:read', 'profile:read', 'wallet:read']) THEN
        RAISE EXCEPTION 'fail: the mixed key should be revoked with its scopes kept';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM apikeys.keys
                    WHERE key_id = 'a0000061' AND revoked_at IS NULL
                      AND scopes = ARRAY['mail:read', 'mail:send']) THEN
        RAISE EXCEPTION 'fail: the mail key changed on down';
    END IF;

    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', me, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    BEGIN
        PERFORM public.kbve_api_key_create('late', ARRAY['forum:write']);
    EXCEPTION WHEN insufficient_privilege THEN
        refused := true;
    END;
    PERFORM public.kbve_api_key_create('still mail', ARRAY['mail:read']);
    EXECUTE 'RESET ROLE';
    IF NOT refused THEN
        RAISE EXCEPTION 'fail: a forum key could be made after down';
    END IF;
    DELETE FROM apikeys.keys WHERE user_id = me AND name = 'still mail';
END;
$$;
