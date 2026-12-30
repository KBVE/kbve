-- Companion test fixtures for 20261204045635_supabase_vault_0_3_2.
-- Run via: ./test-migration.sh 20261204045635_supabase_vault_0_3_2
--
-- The replica creates vault at 0.3.2, so SEED rewinds it to prod's 0.3.1 state.

-- SEED
ALTER FUNCTION vault.create_secret(text, text, text, uuid) RESET search_path;
ALTER FUNCTION vault.update_secret(uuid, text, text, text, uuid) RESET search_path;
UPDATE pg_extension SET extversion = '0.3.1' WHERE extname = 'supabase_vault';

DELETE FROM private.api_tokens WHERE user_id = '00000000-0000-0000-0000-00000000a032';
DELETE FROM vault.secrets WHERE name LIKE 'user/00000000-0000-0000-0000-00000000a032/%';
INSERT INTO auth.users (id, email, aud, role)
VALUES ('00000000-0000-0000-0000-00000000a032', 'vault032@test.local', 'authenticated', 'authenticated')
ON CONFLICT (id) DO NOTHING;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    v_id uuid;
    v_val text;
BEGIN
    IF (SELECT extversion FROM pg_extension WHERE extname = 'supabase_vault') <> '0.3.2' THEN
        RAISE EXCEPTION 'fail: vault not at 0.3.2';
    END IF;
    IF (SELECT proconfig FROM pg_proc WHERE oid = 'vault.create_secret(text, text, text, uuid)'::regprocedure)
           IS DISTINCT FROM '{"search_path=pg_catalog, pg_temp"}'::text[]
       OR (SELECT proconfig FROM pg_proc WHERE oid = 'vault.update_secret(uuid, text, text, text, uuid)'::regprocedure)
           IS DISTINCT FROM '{"search_path=pg_catalog, pg_temp"}'::text[] THEN
        RAISE EXCEPTION 'fail: vault search_path not pinned';
    END IF;

    PERFORM set_config('request.jwt.claims', '{"role":"service_role"}', true);
    v_id := private.set_api_token_internal('00000000-0000-0000-0000-00000000a032', 'vault_check', 'test', 'first-value');
    v_val := private.get_api_token_internal('00000000-0000-0000-0000-00000000a032', v_id);
    IF v_val <> 'first-value' THEN
        RAISE EXCEPTION 'fail: create round trip got %', v_val;
    END IF;
    v_id := private.set_api_token_internal('00000000-0000-0000-0000-00000000a032', 'vault_check', 'test', 'second-value');
    v_val := private.get_api_token_internal('00000000-0000-0000-0000-00000000a032', v_id);
    IF v_val <> 'second-value' THEN
        RAISE EXCEPTION 'fail: update round trip got %', v_val;
    END IF;
END $$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    IF (SELECT extversion FROM pg_extension WHERE extname = 'supabase_vault') <> '0.3.2' THEN
        RAISE EXCEPTION 'fail: down changed the vault version';
    END IF;
END $$;
DELETE FROM private.api_tokens WHERE user_id = '00000000-0000-0000-0000-00000000a032';
DELETE FROM vault.secrets WHERE name LIKE 'user/00000000-0000-0000-0000-00000000a032/%';
