-- Companion test fixtures for 20261126232713_vault_secret_updates_stay_encrypted.
-- Run via: ./test-migration.sh 20261126232713_vault_secret_updates_stay_encrypted
--
-- After up, saving a secret whose name exists keeps it encrypted, and the
-- service-role checks refuse a caller with no role claim. After down, the same
-- calls store the plain value and pass the checks. Every value here is made up.

-- SEED

INSERT INTO auth.users (id, email) VALUES
    ('26232713-0000-0000-0000-000000000001', 'vault-probe@example.test')
ON CONFLICT (id) DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_name   constant text := 'system/probe-26232713';
    v_new    constant text := 'made-up-second-value';
    v_id     uuid;
    v_again  uuid;
    v_row    vault.secrets%ROWTYPE;
    v_read   record;
BEGIN
    PERFORM set_config('request.jwt.claims', '{"role":"service_role"}', true);
    v_id := public.set_vault_secret(v_name, 'made-up-first-value', 'first');
    v_again := public.set_vault_secret(v_name, v_new);

    IF v_again IS DISTINCT FROM v_id THEN
        RAISE EXCEPTION 'fail: saving over a name returned another id';
    END IF;
    SELECT * INTO STRICT v_row FROM vault.secrets WHERE name = v_name;
    IF position(v_new IN v_row.secret) > 0 THEN
        RAISE EXCEPTION 'fail: set_vault_secret stored the plain value on a name collision';
    END IF;
    IF v_row.description IS DISTINCT FROM 'first' THEN
        RAISE EXCEPTION 'fail: saving without a description changed it to %', v_row.description;
    END IF;

    SELECT * INTO STRICT v_read FROM public.get_vault_secret_by_id(v_id);
    IF v_read.decrypted_secret IS DISTINCT FROM v_new THEN
        RAISE EXCEPTION 'fail: the saved value does not decrypt to what was given';
    END IF;

    PERFORM public.set_vault_secret(v_name, v_new, 'second');
    IF (SELECT description FROM vault.secrets WHERE id = v_id) IS DISTINCT FROM 'second' THEN
        RAISE EXCEPTION 'fail: a new description was not saved';
    END IF;
END;
$$;

DO $$
DECLARE
    v_user   constant uuid := '26232713-0000-0000-0000-000000000001';
    v_key    constant text := format('user/%s/tokens/probe/probe_token', v_user);
    v_new    constant text := 'made-up-second-token';
    v_id     uuid;
    v_again  uuid;
BEGIN
    PERFORM set_config('request.jwt.claims',
        json_build_object('role', 'service_role', 'sub', v_user)::text, true);
    v_id := public.set_api_token('probe_token', 'probe', 'made-up-first-token');
    v_again := public.set_api_token('probe_token', 'probe', v_new);

    IF v_again IS DISTINCT FROM v_id THEN
        RAISE EXCEPTION 'fail: saving a token again returned another id';
    END IF;
    IF position(v_new IN (SELECT secret FROM vault.secrets WHERE name = v_key)) > 0 THEN
        RAISE EXCEPTION 'fail: set_api_token stored the plain value on a name collision';
    END IF;
    IF (SELECT decrypted_secret FROM vault.decrypted_secrets WHERE name = v_key) IS DISTINCT FROM v_new THEN
        RAISE EXCEPTION 'fail: the saved token does not decrypt to what was given';
    END IF;
END;
$$;

DO $$
DECLARE
    v_id     uuid := (SELECT id FROM vault.secrets WHERE name = 'system/probe-26232713');
    v_claims text;
    v_call   text;
BEGIN
    FOREACH v_claims IN ARRAY ARRAY[
        '',
        '{"sub":"26232713-0000-0000-0000-000000000001"}',
        '{"sub":"26232713-0000-0000-0000-000000000001","role":"authenticated"}'
    ] LOOP
        PERFORM set_config('request.jwt.claims', v_claims, true);
        FOREACH v_call IN ARRAY ARRAY[
            'SELECT public.set_vault_secret(''system/probe-26232713-refused'', ''made-up'')',
            format('SELECT * FROM public.get_vault_secret_by_id(%L)', v_id),
            'SELECT public.set_api_token(''refused_token'', ''probe'', ''made-up-token'')'
        ] LOOP
            BEGIN
                EXECUTE v_call;
                RAISE EXCEPTION 'fail: claims "%" passed the service-role check of %', v_claims, v_call;
            EXCEPTION WHEN raise_exception THEN
                IF SQLERRM NOT LIKE 'Access denied: Service role required%'
                   AND SQLERRM NOT LIKE 'API token creation is temporarily disabled%' THEN
                    RAISE;
                END IF;
            END;
        END LOOP;
    END LOOP;
END;
$$;

DELETE FROM private.api_tokens WHERE user_id = '26232713-0000-0000-0000-000000000001';
DELETE FROM vault.secrets
 WHERE name LIKE 'system/probe-26232713%' OR name LIKE 'user/26232713-0000-0000-0000-000000000001/%';

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_user constant uuid := '26232713-0000-0000-0000-000000000001';
BEGIN
    PERFORM set_config('request.jwt.claims', '', true);
    PERFORM public.set_vault_secret('system/probe-26232713', 'made-up-first-value');
    PERFORM public.set_vault_secret('system/probe-26232713', 'made-up-second-value');
    IF (SELECT secret FROM vault.secrets WHERE name = 'system/probe-26232713')
       IS DISTINCT FROM 'made-up-second-value' THEN
        RAISE EXCEPTION 'fail: down did not restore the old set_vault_secret';
    END IF;

    PERFORM set_config('request.jwt.claims', json_build_object('sub', v_user)::text, true);
    PERFORM public.set_api_token('probe_token', 'probe', 'made-up-first-token');
    PERFORM public.set_api_token('probe_token', 'probe', 'made-up-second-token');
    IF (SELECT secret FROM vault.secrets WHERE name = format('user/%s/tokens/probe/probe_token', v_user))
       IS DISTINCT FROM 'made-up-second-token' THEN
        RAISE EXCEPTION 'fail: down did not restore the old set_api_token_internal';
    END IF;
END;
$$;

DELETE FROM private.api_tokens WHERE user_id = '26232713-0000-0000-0000-000000000001';
DELETE FROM vault.secrets
 WHERE name LIKE 'system/probe-26232713%' OR name LIKE 'user/26232713-0000-0000-0000-000000000001/%';
