-- A lookup that raises costs the token its claims and not the login.

-- SEED
INSERT INTO auth.users (id) VALUES
    ('a1360000-0000-4000-8000-000000000080')
ON CONFLICT DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('a1360000-0000-4000-8000-000000000080', 'hook_probe_136')
ON CONFLICT DO NOTHING;

CREATE OR REPLACE FUNCTION public.__hook_event() RETURNS jsonb LANGUAGE sql AS $$
    SELECT '{"user_id":"a1360000-0000-4000-8000-000000000080",
             "claims":{"role":"authenticated","kbve_username":"forged","owned_guilds":["1"]}}'::jsonb
$$;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    v_claims jsonb;
BEGIN
    v_claims := public.custom_access_token_hook(public.__hook_event()) -> 'claims';
    IF v_claims ->> 'kbve_username' IS DISTINCT FROM 'hook_probe_136'
       OR v_claims -> 'owned_guilds' IS DISTINCT FROM '[]'::jsonb THEN
        RAISE EXCEPTION 'fail: a working lookup gave %', v_claims;
    END IF;
END;
$$;

BEGIN;
ALTER FUNCTION profile.get_discord_owned_guilds_claim(uuid, timestamptz) RENAME TO __gone;
DO $$
DECLARE
    v_claims jsonb;
BEGIN
    v_claims := public.custom_access_token_hook(public.__hook_event()) -> 'claims';
    IF v_claims IS DISTINCT FROM '{"role":"authenticated"}'::jsonb THEN
        RAISE EXCEPTION 'fail: a broken lookup gave %', v_claims;
    END IF;
END;
$$;
ROLLBACK;

BEGIN;
CREATE OR REPLACE FUNCTION profile.get_discord_owned_guilds_claim(p_user_id uuid, p_now timestamptz DEFAULT statement_timestamp())
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    PERFORM pg_catalog.pg_sleep(30);
    RETURN '[]'::jsonb;
END;
$$;
SET LOCAL statement_timeout = '500ms';
DO $$
DECLARE
    v_claims jsonb;
BEGIN
    v_claims := public.custom_access_token_hook(public.__hook_event()) -> 'claims';
    IF v_claims IS DISTINCT FROM '{"role":"authenticated"}'::jsonb THEN
        RAISE EXCEPTION 'fail: a lookup that timed out gave %', v_claims;
    END IF;
END;
$$;
ROLLBACK;

DO $$
BEGIN
    IF has_function_privilege('anon', 'public.custom_access_token_hook(jsonb)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'public.custom_access_token_hook(jsonb)', 'EXECUTE')
       OR NOT has_function_privilege('supabase_auth_admin', 'public.custom_access_token_hook(jsonb)', 'EXECUTE')
       OR (SELECT pg_get_userbyid(proowner) FROM pg_proc
            WHERE oid = 'public.custom_access_token_hook(jsonb)'::regprocedure) <> 'supabase_auth_admin' THEN
        RAISE EXCEPTION 'fail: the hook''s owner or grants moved';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
BEGIN;
ALTER FUNCTION profile.get_discord_owned_guilds_claim(uuid, timestamptz) RENAME TO __gone;
DO $$
BEGIN
    BEGIN
        PERFORM public.custom_access_token_hook(public.__hook_event());
    EXCEPTION WHEN undefined_function THEN
        RETURN;
    END;
    RAISE EXCEPTION 'fail: the old hook did not raise';
END;
$$;
ROLLBACK;
DROP FUNCTION public.__hook_event();
