-- migrate:up

-- The pgsodium extension leaves its schema, its management functions and five
-- functions that take a key by number to PUBLIC. Nothing here uses them: the
-- vault encrypts with its own functions since supabase_vault 0.3, no column
-- carries a masking label, and pgsodium.key is empty. So PUBLIC loses them.
-- pgsodium_keyiduser, the extension's own role, holds the five and the schema
-- by name, as it does their siblings; no login role is a member.
--
-- The schema is what closes a function added later, to all but the members of
-- pg_read_all_data and pg_write_all_data, who hold every schema. A default
-- privilege cannot: IN SCHEMA only adds to the built-in grant to PUBLIC, and
-- without it the change reaches every schema supabase_admin creates functions
-- in.
--
-- The grants are in the catalog, so a physical restore and an extension update
-- that replaces a function keep them. Dropping and creating the extension
-- brings PUBLIC back: schemas/sql/advisor/kbve.sql reports it.

REVOKE EXECUTE ON FUNCTION
    pgsodium.mask_role(regrole, text, text),
    pgsodium.update_mask(oid, boolean),
    pgsodium.enable_security_label_trigger(),
    pgsodium.disable_security_label_trigger(),
    pgsodium.get_key_by_id(uuid),
    pgsodium.get_key_by_name(text),
    pgsodium.get_named_keys(text),
    pgsodium.create_key(pgsodium.key_type, text, bytea, bytea, uuid, bytea, timestamptz, text)
FROM PUBLIC;

REVOKE EXECUTE ON FUNCTION
    pgsodium.crypto_generichash(bytea, bigint, bytea),
    pgsodium.crypto_shorthash(bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20(bigint, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor(bytea, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor_ic(bytea, bytea, bigint, bigint, bytea)
FROM PUBLIC;
GRANT EXECUTE ON FUNCTION
    pgsodium.crypto_generichash(bytea, bigint, bytea),
    pgsodium.crypto_shorthash(bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20(bigint, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor(bytea, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor_ic(bytea, bytea, bigint, bigint, bytea)
TO pgsodium_keyiduser;

REVOKE USAGE ON SCHEMA pgsodium FROM PUBLIC;
GRANT USAGE ON SCHEMA pgsodium TO pgsodium_keyiduser;

DO $$
DECLARE
    left_open text;
BEGIN
    SELECT string_agg(p.oid::regprocedure::text, ', ') INTO left_open
      FROM pg_proc p
     WHERE p.pronamespace = 'pgsodium'::regnamespace
       AND (p.prosecdef OR p.prosrc ~ '_by_id$')
       AND EXISTS (SELECT 1 FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
                    WHERE a.grantee = 0 AND a.privilege_type = 'EXECUTE');
    IF left_open IS NOT NULL THEN
        RAISE EXCEPTION 'still executable by PUBLIC: %', left_open;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_namespace n, aclexplode(n.nspacl) a
                WHERE n.nspname = 'pgsodium' AND a.grantee = 0) THEN
        RAISE EXCEPTION 'schema pgsodium is still open to PUBLIC';
    END IF;
END $$;

-- migrate:down

-- dbmate rolls back the highest version, which need not be the last applied.
DO $$
BEGIN
    IF current_setting('app.allow_extension_functions_down', true) IS DISTINCT FROM 'on' THEN
        RAISE EXCEPTION 'refusing to undo 20261224013611_extension_functions_by_role: it would give PUBLIC back the pgsodium schema and 13 of its functions; set app.allow_extension_functions_down=on to proceed';
    END IF;
END $$;

REVOKE USAGE ON SCHEMA pgsodium FROM pgsodium_keyiduser;
GRANT USAGE ON SCHEMA pgsodium TO PUBLIC;

REVOKE EXECUTE ON FUNCTION
    pgsodium.crypto_generichash(bytea, bigint, bytea),
    pgsodium.crypto_shorthash(bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20(bigint, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor(bytea, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor_ic(bytea, bytea, bigint, bigint, bytea)
FROM pgsodium_keyiduser;
GRANT EXECUTE ON FUNCTION
    pgsodium.crypto_generichash(bytea, bigint, bytea),
    pgsodium.crypto_shorthash(bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20(bigint, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor(bytea, bytea, bigint, bytea),
    pgsodium.crypto_stream_xchacha20_xor_ic(bytea, bytea, bigint, bigint, bytea)
TO PUBLIC;

GRANT EXECUTE ON FUNCTION
    pgsodium.mask_role(regrole, text, text),
    pgsodium.update_mask(oid, boolean),
    pgsodium.enable_security_label_trigger(),
    pgsodium.disable_security_label_trigger(),
    pgsodium.get_key_by_id(uuid),
    pgsodium.get_key_by_name(text),
    pgsodium.get_named_keys(text),
    pgsodium.create_key(pgsodium.key_type, text, bytea, bytea, uuid, bytea, timestamptz, text)
TO PUBLIC;
