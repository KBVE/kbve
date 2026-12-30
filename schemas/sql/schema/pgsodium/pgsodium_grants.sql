-- Grants on the pgsodium extension's schema and functions. Mirror of
-- 20261224013611. The extension owns the schema; only who may call into it is
-- ours.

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
