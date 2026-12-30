-- Companion test fixtures for 20261224013611_extension_functions_by_role.
-- Run via: ./test-migration.sh 20261224013611_extension_functions_by_role
--
-- After up: a plain login role is refused each of the thirteen functions, by the
-- schema and by the function's own grant, and one added later by the schema. No
-- role but the owners and pgsodium_keyiduser's members may execute one, every
-- role that saves or reads a vault secret still can, and a service role still
-- alters its own tables under pgsodium's event trigger.
--
-- PLAIN_ROLLBACK_REFUSED app.allow_extension_functions_down

-- SEED

DROP TABLE IF EXISTS public.__sql542_fn;
CREATE TABLE public.__sql542_fn (fn regprocedure PRIMARY KEY, call text NOT NULL);
INSERT INTO public.__sql542_fn VALUES
    ('pgsodium.mask_role(regrole,text,text)', 'pgsodium.mask_role(NULL, NULL, NULL)'),
    ('pgsodium.update_mask(oid,boolean)', 'pgsodium.update_mask(NULL, false)'),
    ('pgsodium.enable_security_label_trigger()', 'pgsodium.enable_security_label_trigger()'),
    ('pgsodium.disable_security_label_trigger()', 'pgsodium.disable_security_label_trigger()'),
    ('pgsodium.get_key_by_id(uuid)', 'pgsodium.get_key_by_id(NULL)'),
    ('pgsodium.get_key_by_name(text)', 'pgsodium.get_key_by_name(NULL)'),
    ('pgsodium.get_named_keys(text)', 'pgsodium.get_named_keys(NULL)'),
    ('pgsodium.create_key(pgsodium.key_type,text,bytea,bytea,uuid,bytea,timestamptz,text)', 'pgsodium.create_key()'),
    ('pgsodium.crypto_generichash(bytea,bigint,bytea)', 'pgsodium.crypto_generichash(NULL::bytea, NULL::bigint)'),
    ('pgsodium.crypto_shorthash(bytea,bigint,bytea)', 'pgsodium.crypto_shorthash(NULL::bytea, NULL::bigint)'),
    ('pgsodium.crypto_stream_xchacha20(bigint,bytea,bigint,bytea)', 'pgsodium.crypto_stream_xchacha20(NULL::bigint, NULL::bytea, NULL::bigint)'),
    ('pgsodium.crypto_stream_xchacha20_xor(bytea,bytea,bigint,bytea)', 'pgsodium.crypto_stream_xchacha20_xor(NULL::bytea, NULL::bytea, NULL::bigint)'),
    ('pgsodium.crypto_stream_xchacha20_xor_ic(bytea,bytea,bigint,bigint,bytea)', 'pgsodium.crypto_stream_xchacha20_xor_ic(NULL::bytea, NULL::bytea, NULL::bigint, NULL::bigint)');
GRANT SELECT ON public.__sql542_fn TO PUBLIC;

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'sql542_plain') THEN
        CREATE ROLE sql542_plain LOGIN;
    END IF;
END $$;

-- Every grant in the vault schema, to compare after up.
DROP TABLE IF EXISTS public.__sql542_vault;
CREATE TABLE public.__sql542_vault AS
SELECT p.oid::regprocedure::text AS obj, r.rolname, has_function_privilege(r.oid, p.oid, 'EXECUTE')::text AS may
  FROM pg_proc p, pg_roles r WHERE p.pronamespace = 'vault'::regnamespace
UNION ALL
SELECT c.oid::regclass::text, r.rolname,
       concat_ws(',', has_table_privilege(r.oid, c.oid, 'SELECT'), has_table_privilege(r.oid, c.oid, 'INSERT'),
                      has_table_privilege(r.oid, c.oid, 'UPDATE'), has_table_privilege(r.oid, c.oid, 'DELETE'))
  FROM pg_class c, pg_roles r WHERE c.relnamespace = 'vault'::regnamespace AND c.relkind IN ('r', 'v');

DELETE FROM discordsh.guild_tokens WHERE server_id = '941542000000000001';
DELETE FROM discordsh.listings WHERE listing_id = '941542000000000001';
DELETE FROM private.api_tokens WHERE user_id = '00000000-0000-4000-8000-000000000542';
DELETE FROM vault.secrets WHERE name ~ '^(sql542/|service/sql542|user/00000000-0000-4000-8000-000000000542/|guild/941542000000000001/)';
INSERT INTO auth.users (id, email, aud, role)
VALUES ('00000000-0000-4000-8000-000000000542', 'sql542@test.local', 'authenticated', 'authenticated')
ON CONFLICT (id) DO NOTHING;
INSERT INTO discordsh.listings (listing_id, kind, owner_id, name, summary, categories, status, verified_at)
VALUES ('941542000000000001', 'server', '00000000-0000-4000-8000-000000000542', 'sql542', 'x', '{1}', 1, now());
INSERT INTO discordsh.servers (server_id, invite_code) VALUES ('941542000000000001', 'sql542');

-- Saved before up, read after it.
SELECT vault.create_secret('value-before', 'sql542/before');

-- ASSERT_AFTER_UP

-- Each call is refused by the schema, then, in a transaction that lends the role
-- the schema, by the function's own grant.
CREATE FUNCTION pg_temp.refused(p_schema_lent boolean) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    f record;
    want text;
BEGIN
    IF (SELECT count(*) FROM public.__sql542_fn) <> 13 THEN RAISE EXCEPTION 'fail: not thirteen functions'; END IF;
    FOR f IN SELECT split_part(split_part(fn::text, '(', 1), '.', 2) AS name, call FROM public.__sql542_fn LOOP
        want := CASE WHEN p_schema_lent THEN 'permission denied for function ' || f.name
                     ELSE 'permission denied for schema pgsodium' END;
        BEGIN
            EXECUTE 'SELECT ' || f.call;
            RAISE EXCEPTION 'fail: % ran for a plain login role', f.name;
        EXCEPTION WHEN insufficient_privilege THEN
            IF SQLERRM <> want THEN
                RAISE EXCEPTION 'fail: % was refused for another reason: %', f.name, SQLERRM;
            END IF;
        END;
    END LOOP;
END $$;
GRANT EXECUTE ON FUNCTION pg_temp.refused(boolean) TO sql542_plain;
SET ROLE sql542_plain;
SELECT pg_temp.refused(false);
RESET ROLE;
BEGIN;
GRANT USAGE ON SCHEMA pgsodium TO sql542_plain;
SET LOCAL ROLE sql542_plain;
SELECT pg_temp.refused(true);
ROLLBACK;

-- A function added later, by the role the extension's own belong to, starts with
-- EXECUTE for PUBLIC; the schema keeps it out of reach all the same.
BEGIN;
SET LOCAL ROLE supabase_admin;
CREATE FUNCTION pgsodium.__sql542_later() RETURNS int LANGUAGE sql AS 'SELECT 1';
SET LOCAL ROLE sql542_plain;
DO $$ BEGIN
    PERFORM pgsodium.__sql542_later();
    RAISE EXCEPTION 'fail: a function added later ran for a plain login role';
EXCEPTION WHEN insufficient_privilege THEN
    IF SQLERRM <> 'permission denied for schema pgsodium' THEN RAISE; END IF;
END $$;
ROLLBACK;

DO $$
DECLARE
    bad text;
BEGIN
    SELECT string_agg(r.rolname || ' ' || f.fn::text, ', ') INTO bad
      FROM public.__sql542_fn f JOIN pg_proc p ON p.oid = f.fn CROSS JOIN pg_roles r
     WHERE NOT r.rolsuper
       AND has_function_privilege(r.oid, f.fn, 'EXECUTE')
       AND NOT ((p.proname = 'create_key' OR NOT p.prosecdef) AND pg_has_role(r.oid, 'pgsodium_keyiduser', 'USAGE'));
    IF bad IS NOT NULL THEN RAISE EXCEPTION 'fail: still executable: %', bad; END IF;

    SELECT string_agg(r.rolname, ', ') INTO bad
      FROM pg_roles r
     WHERE NOT r.rolsuper AND has_schema_privilege(r.oid, 'pgsodium', 'USAGE')
       AND NOT pg_has_role(r.oid, 'pgsodium_keyiduser', 'USAGE')
       AND NOT pg_has_role(r.oid, 'pg_read_all_data', 'USAGE')
       AND NOT pg_has_role(r.oid, 'pg_write_all_data', 'USAGE');
    IF bad IS NOT NULL THEN RAISE EXCEPTION 'fail: may still use the schema: %', bad; END IF;

    SELECT string_agg(r.rolname, ', ') INTO bad
      FROM pg_roles r
     WHERE NOT r.rolsuper AND r.rolname !~ '^pgsodium_' AND pg_has_role(r.oid, 'pgsodium_keyiduser', 'MEMBER');
    IF bad IS NOT NULL THEN RAISE EXCEPTION 'fail: a member of the pgsodium roles: %', bad; END IF;

    SELECT string_agg(b.rolname || ' ' || b.obj, ', ') INTO bad
      FROM public.__sql542_vault b
     WHERE b.may IS DISTINCT FROM CASE WHEN b.obj LIKE '%(%'
               THEN has_function_privilege(b.rolname, b.obj::regprocedure, 'EXECUTE')::text
               ELSE concat_ws(',', has_table_privilege(b.rolname, b.obj, 'SELECT'), has_table_privilege(b.rolname, b.obj, 'INSERT'),
                                   has_table_privilege(b.rolname, b.obj, 'UPDATE'), has_table_privilege(b.rolname, b.obj, 'DELETE')) END;
    IF bad IS NOT NULL THEN RAISE EXCEPTION 'fail: vault rights changed: %', bad; END IF;
END $$;

-- The vault itself, as each role that holds it.
CREATE FUNCTION pg_temp.vault_round_trip(p_name text) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    v_id uuid;
BEGIN
    IF (SELECT decrypted_secret FROM vault.decrypted_secrets WHERE name = 'sql542/before') IS DISTINCT FROM 'value-before' THEN
        RAISE EXCEPTION 'fail: % cannot read a secret saved before', current_user;
    END IF;
    v_id := vault.create_secret('first', p_name);
    PERFORM vault.update_secret(v_id, 'second');
    IF (SELECT decrypted_secret FROM vault.decrypted_secrets WHERE id = v_id) IS DISTINCT FROM 'second' THEN
        RAISE EXCEPTION 'fail: % does not read back what it saved', current_user;
    END IF;
    IF (SELECT secret FROM vault.secrets WHERE id = v_id) LIKE '%second%' THEN
        RAISE EXCEPTION 'fail: the secret is stored in the clear';
    END IF;
    DELETE FROM vault.secrets WHERE id = v_id;
    IF EXISTS (SELECT 1 FROM vault.secrets WHERE id = v_id) THEN
        RAISE EXCEPTION 'fail: % cannot delete a secret', current_user;
    END IF;
END $$;
GRANT EXECUTE ON FUNCTION pg_temp.vault_round_trip(text) TO service_role, supabase_admin;
SELECT pg_temp.vault_round_trip('sql542/postgres');
SET ROLE service_role;
SELECT pg_temp.vault_round_trip('sql542/service_role');
RESET ROLE;
SET ROLE supabase_admin;
SELECT pg_temp.vault_round_trip('sql542/supabase_admin');
RESET ROLE;

-- Our own functions over it, as the role the services call them with.
BEGIN;
SET LOCAL ROLE service_role;
SELECT set_config('request.jwt.claims', '{"role":"service_role"}', true),
       set_config('request.jwt.claim.role', 'service_role', true);
DO $$
DECLARE
    c_user  constant uuid := '00000000-0000-4000-8000-000000000542';
    c_guild constant text := '941542000000000001';
    v_id uuid;
    r record;
BEGIN
    v_id := public.set_vault_secret('service/sql542', 'first');
    v_id := public.set_vault_secret('service/sql542', 'second');
    IF (SELECT decrypted_secret FROM public.get_vault_secret_by_id(v_id)) IS DISTINCT FROM 'second' THEN
        RAISE EXCEPTION 'fail: set_vault_secret / get_vault_secret_by_id';
    END IF;

    v_id := private.set_api_token_internal(c_user, 'sql542', 'test', 'token-value');
    IF private.get_api_token_internal(c_user, v_id) IS DISTINCT FROM 'token-value' THEN
        RAISE EXCEPTION 'fail: api token round trip';
    END IF;
    PERFORM private.delete_api_token_internal(c_user, v_id);

    SELECT * INTO r FROM discordsh.service_set_guild_token(c_user, c_guild, 'github', 'default', 'guild-token-value');
    IF NOT r.success OR discordsh.bot_get_guild_token(c_guild, 'github') IS DISTINCT FROM 'guild-token-value' THEN
        RAISE EXCEPTION 'fail: guild token round trip: %', r.message;
    END IF;
    SELECT * INTO r FROM discordsh.service_delete_guild_token(c_user, c_guild, r.token_id);
    IF NOT r.success OR EXISTS (SELECT 1 FROM vault.secrets WHERE name LIKE 'guild/941542000000000001/%') THEN
        RAISE EXCEPTION 'fail: guild token delete: %', r.message;
    END IF;
END $$;
ROLLBACK;

-- pgsodium's event trigger runs as whoever alters a table: GoTrue's, Storage's
-- and Windmill's own migrations.
DO $$
DECLARE
    r record;
BEGIN
    FOR r IN SELECT * FROM (VALUES ('supabase_auth_admin', 'auth'), ('supabase_storage_admin', 'storage'), ('windmill', 'windmill')) v(who, sch) LOOP
        EXECUTE format('SET LOCAL ROLE %I', r.who);
        EXECUTE format('CREATE TABLE %I.__sql542 (a int)', r.sch);
        EXECUTE format('ALTER TABLE %I.__sql542 ADD COLUMN b text', r.sch);
        EXECUTE format('DROP TABLE %I.__sql542', r.sch);
        RESET ROLE;
    END LOOP;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    bad text;
BEGIN
    SELECT string_agg(fn::text, ', ') INTO bad FROM public.__sql542_fn
     WHERE NOT has_function_privilege('sql542_plain', fn, 'EXECUTE');
    IF bad IS NOT NULL THEN RAISE EXCEPTION 'fail: down did not put back: %', bad; END IF;
    IF (SELECT nspacl::text FROM pg_namespace WHERE nspname = 'pgsodium') <> '{supabase_admin=UC/supabase_admin,=U/supabase_admin}' THEN
        RAISE EXCEPTION 'fail: down left other rights on the schema';
    END IF;
    IF (SELECT decrypted_secret FROM vault.decrypted_secrets WHERE name = 'sql542/before') IS DISTINCT FROM 'value-before' THEN
        RAISE EXCEPTION 'fail: the secret did not survive';
    END IF;
END $$;

DELETE FROM discordsh.guild_tokens WHERE server_id = '941542000000000001';
DELETE FROM discordsh.listings WHERE listing_id = '941542000000000001';
DELETE FROM vault.secrets WHERE name ~ '^(sql542/|service/sql542)';
DROP TABLE public.__sql542_fn, public.__sql542_vault;
DROP ROLE sql542_plain;
