-- apikeys — KBVE account API keys (mirror of 20261120010000_apikeys_schema_init, 20261126194127_apikeys_ops_read_scope, 20261216111035_apikeys_ops_run_scope)
--
-- Long-lived, scoped, revocable keys for scripts and agents, resolved in the
-- database rather than turned into JWTs (only GoTrue signs). Only sha256(key)
-- is stored. Plan: docs/plans/kbve-api-keys. Functions: apikeys_rpcs.sql.
-- Consumers adopt keys by asking apikeys.caller(scope) for an identity; the
-- mail read wrappers in schema/mail/mail_rpcs.sql are the first.

CREATE SCHEMA IF NOT EXISTS apikeys;
REVOKE ALL ON SCHEMA apikeys FROM PUBLIC, anon, authenticated, service_role;

CREATE TABLE IF NOT EXISTS apikeys.keys (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    key_id       text        NOT NULL UNIQUE CHECK (key_id ~ '^[0-9a-f]{8}$'),
    key_hash     text        NOT NULL UNIQUE CHECK (key_hash ~ '^[0-9a-f]{64}$'),
    -- Each service that adopts keys adds its scopes to this list.
    scopes       text[]      NOT NULL CHECK (
                                 cardinality(scopes) > 0
                                 AND scopes <@ ARRAY['mail:read', 'mail:send', 'ops:read', 'ops:run', 'forum:write', 'wallet:read', 'profile:read']::text[]
                             ),
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz,
    expires_at   timestamptz,
    revoked_at   timestamptz
);

CREATE INDEX IF NOT EXISTS keys_user_live_idx ON apikeys.keys (user_id) WHERE revoked_at IS NULL;

ALTER TABLE apikeys.keys ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON apikeys.keys FROM PUBLIC, anon, authenticated, service_role;
