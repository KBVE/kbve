-- Companion test fixtures for 20261219011927_discordsh_audit_hardening.
-- Run via: ./test-migration.sh 20261219011927_discordsh_audit_hardening
--
-- Without a JWT the token functions refuse; a banned listing's token is not
-- served; C1 controls and U+061C are unsafe text; the moderation log takes
-- no edits but still lets a listing go; the four unused functions are gone.

-- SEED

DELETE FROM discordsh.guild_tokens WHERE server_id = '941395000000000031';
DELETE FROM discordsh.listings WHERE listing_id = '941395000000000031';
INSERT INTO auth.users (id) VALUES ('da395000-0000-4000-8000-000000000031')
ON CONFLICT (id) DO NOTHING;
INSERT INTO discordsh.listings (listing_id, kind, owner_id, name, summary, categories, status, verified_at)
VALUES ('941395000000000031', 'server', 'da395000-0000-4000-8000-000000000031', 'Hardening', 'Audit', '{1}', 1, NOW());
INSERT INTO discordsh.servers (server_id, invite_code) VALUES ('941395000000000031', 'hardening');
SELECT vault.create_secret('s3cret-d4', 'discordsh_test_d4_' || gen_random_uuid())
 WHERE NOT EXISTS (SELECT 1 FROM vault.secrets WHERE name LIKE 'discordsh_test_d4_%');
INSERT INTO discordsh.guild_tokens (server_id, token_name, service, vault_key)
SELECT '941395000000000031', 'hardening', 'webhook', name
  FROM vault.secrets WHERE name LIKE 'discordsh_test_d4_%' LIMIT 1;
INSERT INTO discordsh.moderation_log (listing_id, action, detail)
VALUES ('941395000000000031', 'status', '{"test": "d5"}');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.service_get_guild_token(UUID, TEXT, UUID)',
        'discordsh.proxy_cast_vote(TEXT)',
        'discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)',
        'discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN RAISE EXCEPTION 'fail: % survived', f; END IF;
    END LOOP;
    IF EXISTS (SELECT 1 FROM pg_proc p
                WHERE (p.pronamespace = 'discordsh'::regnamespace OR p.proname = 'bot_get_guild_token')
                  AND p.prosrc LIKE '%auth.role() <> %') THEN
        RAISE EXCEPTION 'fail: a role guard still lets a missing JWT through';
    END IF;
END;
$$;

-- No JWT at all is refused.
DO $$
BEGIN
    PERFORM set_config('request.jwt.claims', '', true);
    PERFORM set_config('request.jwt.claim.role', '', true);
    BEGIN
        PERFORM discordsh.bot_get_guild_token('941395000000000031', 'webhook');
        RAISE EXCEPTION 'fail: a token was served without a JWT';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE 'Access denied%' THEN RAISE; END IF;
    END;
    BEGIN
        PERFORM discordsh.service_list_guild_tokens('da395000-0000-4000-8000-000000000031', '941395000000000031');
        RAISE EXCEPTION 'fail: tokens were listed without a JWT';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE 'Access denied%' THEN RAISE; END IF;
    END;
END;
$$;

-- A banned listing's token is not served; a live one's is.
DO $$
BEGIN
    PERFORM set_config('request.jwt.claims', '{"role": "service_role"}', true);
    IF discordsh.bot_get_guild_token('941395000000000031', 'webhook') IS DISTINCT FROM 's3cret-d4' THEN
        RAISE EXCEPTION 'fail: a live listing''s token was not served';
    END IF;
    UPDATE discordsh.listings SET status = 4 WHERE listing_id = '941395000000000031';
    IF discordsh.bot_get_guild_token('941395000000000031', 'webhook') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a banned listing''s token was served';
    END IF;
    IF public.bot_get_guild_token('941395000000000031', 'webhook') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the public wrapper served a banned listing''s token';
    END IF;
    UPDATE discordsh.listings SET status = 1 WHERE listing_id = '941395000000000031';
END;
$$;

DO $$
BEGIN
    IF discordsh.is_safe_text(E'a\u0085b') OR discordsh.is_safe_text(E'a\u009Bb')
       OR discordsh.is_safe_text(E'a؜b') THEN
        RAISE EXCEPTION 'fail: C1 or U+061C passed as safe text';
    END IF;
    IF NOT discordsh.is_safe_text(E'café   العربية') THEN
        RAISE EXCEPTION 'fail: ordinary non-ASCII text was refused';
    END IF;
END;
$$;

DO $$
BEGIN
    BEGIN
        UPDATE discordsh.moderation_log SET detail = '{}' WHERE detail = '{"test": "d5"}';
        RAISE EXCEPTION 'fail: a log row was edited';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        DELETE FROM discordsh.moderation_log WHERE detail = '{"test": "d5"}';
        RAISE EXCEPTION 'fail: a log row was deleted';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    IF has_table_privilege('service_role', 'discordsh.moderation_log', 'UPDATE')
       OR has_table_privilege('service_role', 'discordsh.moderation_log', 'DELETE')
       OR NOT has_table_privilege('service_role', 'discordsh.moderation_log', 'INSERT') THEN
        RAISE EXCEPTION 'fail: service_role can do other than append to the log';
    END IF;

    DELETE FROM discordsh.guild_tokens WHERE server_id = '941395000000000031';
    DELETE FROM discordsh.listings WHERE listing_id = '941395000000000031';
    IF NOT EXISTS (SELECT 1 FROM discordsh.moderation_log
                    WHERE detail = '{"test": "d5"}' AND listing_id IS NULL) THEN
        RAISE EXCEPTION 'fail: a deleted listing did not let go of its log rows';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.service_get_guild_token(UUID, TEXT, UUID)',
        'discordsh.proxy_cast_vote(TEXT)',
        'discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)',
        'discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT)'
    ] LOOP
        IF to_regprocedure(f) IS NULL THEN RAISE EXCEPTION 'fail: % not restored', f; END IF;
        IF has_function_privilege('authenticated', f, 'EXECUTE') OR has_function_privilege('anon', f, 'EXECUTE')
           OR NOT has_function_privilege('service_role', f, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % came back with other grants', f;
        END IF;
    END LOOP;
    IF (SELECT count(*) FROM pg_proc p
         WHERE (p.pronamespace = 'discordsh'::regnamespace OR p.proname = 'bot_get_guild_token')
           AND p.prosrc LIKE '%auth.role() <> %') <> 7 THEN
        RAISE EXCEPTION 'fail: the seven role guards were not restored';
    END IF;
    IF NOT discordsh.is_safe_text(E'a\u0085b') THEN
        RAISE EXCEPTION 'fail: is_safe_text was not restored';
    END IF;
    IF NOT has_table_privilege('service_role', 'discordsh.moderation_log', 'DELETE') THEN
        RAISE EXCEPTION 'fail: the log grants were not restored';
    END IF;
END;
$$;

DELETE FROM discordsh.moderation_log WHERE detail = '{"test": "d5"}';
DELETE FROM vault.secrets WHERE name LIKE 'discordsh_test_d4_%';
