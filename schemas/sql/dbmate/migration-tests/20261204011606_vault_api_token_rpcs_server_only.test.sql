-- Companion test fixtures for 20261204011606_vault_api_token_rpcs_server_only.
-- Run via: ./test-migration.sh 20261204011606_vault_api_token_rpcs_server_only

-- SEED
SELECT 1;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.set_api_token(text, text, text, text)',
        'public.get_api_token(uuid)',
        'public.list_api_tokens()',
        'public.delete_api_token(uuid)',
        'public.toggle_api_token_status(uuid, boolean)'
    ] LOOP
        IF has_function_privilege('anon', fn::regprocedure, 'EXECUTE')
           OR has_function_privilege('authenticated', fn::regprocedure, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % still executable by a client role', fn;
        END IF;
        IF NOT has_function_privilege((SELECT proowner::regrole::text FROM pg_proc WHERE oid = fn::regprocedure), fn::regprocedure, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % owner lost EXECUTE', fn;
        END IF;
    END LOOP;
    IF NOT has_function_privilege('service_role', 'public.get_api_token(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role lost EXECUTE';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY[
        'public.set_api_token(text, text, text, text)',
        'public.get_api_token(uuid)',
        'public.list_api_tokens()',
        'public.delete_api_token(uuid)',
        'public.toggle_api_token_status(uuid, boolean)'
    ] LOOP
        IF NOT has_function_privilege('authenticated', fn::regprocedure, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % not back for authenticated', fn;
        END IF;
    END LOOP;
END $$;
