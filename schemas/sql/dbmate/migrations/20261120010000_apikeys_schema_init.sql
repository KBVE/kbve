-- migrate:up

-- ============================================================
-- APIKEYS — KBVE account keys, resolved in the database
--
-- A key is a long-lived, scoped, revocable credential for scripts and
-- agents, so they stop borrowing an hour-long session token. Plan:
-- docs/plans/kbve-api-keys (GitLab #38).
--
-- The key is resolved here rather than turned into a JWT by a service.
-- Only GoTrue should hold signing material
-- (docs/plans/jwt-signing-secret-containment), and mail's reads must stay
-- out of reach of the service key (20260914120000_mail_reads_auth_uid).
-- So the caller sends the key itself in the x-kbve-key header, PostgREST
-- exposes it as request.headers, and apikeys.caller() answers with the
-- key's owner. A stolen service key still reads no mailbox, and nothing
-- new can sign a token.
--
-- Only sha256(key) is stored. A key carries 192 random bits, so a fast
-- hash is enough and the lookup is one index hit.
--
-- An RPC adopts keys by asking apikeys.caller(scope) for its identity in
-- place of auth.uid(), and by granting EXECUTE to anon: the key, not the
-- role, is the credential. auth.uid() still wins whenever a session JWT is
-- present, so every existing caller is unaffected.
--
-- Depends on: 20260914120000_mail_reads_auth_uid
-- ============================================================

CREATE SCHEMA IF NOT EXISTS apikeys;
REVOKE ALL ON SCHEMA apikeys FROM PUBLIC, anon, authenticated, service_role;

CREATE TABLE apikeys.keys (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    name         text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    key_id       text        NOT NULL UNIQUE CHECK (key_id ~ '^[0-9a-f]{8}$'),
    key_hash     text        NOT NULL UNIQUE CHECK (key_hash ~ '^[0-9a-f]{64}$'),
    -- Each service that adopts keys adds its scopes to this list.
    scopes       text[]      NOT NULL CHECK (
                                 cardinality(scopes) > 0
                                 AND scopes <@ ARRAY['mail:read', 'mail:send']::text[]
                             ),
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz,
    expires_at   timestamptz,
    revoked_at   timestamptz
);

CREATE INDEX keys_user_live_idx ON apikeys.keys (user_id) WHERE revoked_at IS NULL;

ALTER TABLE apikeys.keys ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON apikeys.keys FROM PUBLIC, anon, authenticated, service_role;

-- ===========================================
-- RESOLUTION
-- ===========================================

CREATE OR REPLACE FUNCTION apikeys.hash(p_key text)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT encode(extensions.digest(convert_to(p_key, 'UTF8'), 'sha256'), 'hex');
$$;

-- The key's owner and scopes, or nothing. Shared by caller() and resolve().
CREATE OR REPLACE FUNCTION apikeys.lookup(p_scope text)
RETURNS apikeys.keys
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_key text := NULLIF(current_setting('request.headers', true), '')::jsonb ->> 'x-kbve-key';
    v_row apikeys.keys;
BEGIN
    IF v_key IS NULL OR v_key NOT LIKE 'kbve\_%' THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;

    SELECT * INTO v_row
      FROM apikeys.keys
     WHERE key_hash = apikeys.hash(v_key)
       AND revoked_at IS NULL
       AND (expires_at IS NULL OR expires_at > now());
    IF NOT FOUND THEN
        RAISE EXCEPTION 'invalid api key' USING ERRCODE = '28000';
    END IF;

    -- 42501 is insufficient_privilege, which PostgREST answers as 403.
    IF NOT (p_scope = ANY (v_row.scopes)) THEN
        RAISE EXCEPTION 'api key lacks scope %', p_scope USING ERRCODE = '42501';
    END IF;

    -- At most once a minute, and never in a read-only transaction (a GET).
    IF (v_row.last_used_at IS NULL OR v_row.last_used_at < now() - interval '1 minute')
       AND current_setting('transaction_read_only') = 'off' THEN
        UPDATE apikeys.keys SET last_used_at = now() WHERE id = v_row.id;
    END IF;

    RETURN v_row;
END;
$$;

-- The identity an RPC acts for: the session's user if there is a session,
-- otherwise the owner of the key in x-kbve-key, provided it carries p_scope.
CREATE OR REPLACE FUNCTION apikeys.caller(p_scope text)
RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NOT NULL THEN
        RETURN v_uid;
    END IF;
    RETURN (apikeys.lookup(p_scope)).user_id;
END;
$$;

ALTER FUNCTION apikeys.hash(text) OWNER TO postgres;
ALTER FUNCTION apikeys.lookup(text) OWNER TO postgres;
ALTER FUNCTION apikeys.caller(text) OWNER TO postgres;
REVOKE ALL ON FUNCTION apikeys.hash(text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION apikeys.lookup(text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION apikeys.caller(text) FROM PUBLIC, anon, authenticated, service_role;

-- For services that need the key's owner without a database read of their
-- own, such as jedi's resolver: who the key is, and what it may do.
CREATE OR REPLACE FUNCTION public.kbve_api_key_resolve(p_scope text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_row apikeys.keys := apikeys.lookup(p_scope);
BEGIN
    RETURN jsonb_build_object(
        'user_id', v_row.user_id,
        'key_id',  v_row.key_id,
        'scopes',  to_jsonb(v_row.scopes)
    );
END;
$$;

-- ===========================================
-- MANAGEMENT (session only: a key cannot make or revoke keys)
-- ===========================================

CREATE OR REPLACE FUNCTION public.kbve_api_key_create(p_name text, p_scopes text[])
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid    uuid := (SELECT auth.uid());
    v_key_id text;
    v_key    text;
    v_row    apikeys.keys;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    IF (SELECT count(*) FROM apikeys.keys WHERE user_id = v_uid AND revoked_at IS NULL) >= 20 THEN
        RAISE EXCEPTION 'too many keys; revoke one first' USING ERRCODE = '54000';
    END IF;

    v_key_id := encode(extensions.gen_random_bytes(4), 'hex');
    -- 24 bytes is 32 base64 characters with no padding; made URL-safe.
    v_key := 'kbve_' || v_key_id || '_'
          || translate(encode(extensions.gen_random_bytes(24), 'base64'), '+/', '-_');

    INSERT INTO apikeys.keys (user_id, name, key_id, key_hash, scopes)
    VALUES (v_uid, btrim(p_name), v_key_id, apikeys.hash(v_key),
            ARRAY(SELECT DISTINCT unnest(p_scopes) ORDER BY 1))
    RETURNING * INTO v_row;

    -- The only time the key itself leaves the database.
    RETURN jsonb_build_object(
        'id', v_row.id, 'key_id', v_row.key_id, 'key', v_key,
        'name', v_row.name, 'scopes', to_jsonb(v_row.scopes), 'created_at', v_row.created_at
    );
END;
$$;

CREATE OR REPLACE FUNCTION public.kbve_api_key_list()
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
                   'id', k.id, 'key_id', k.key_id, 'name', k.name,
                   'scopes', to_jsonb(k.scopes), 'created_at', k.created_at,
                   'last_used_at', k.last_used_at, 'expires_at', k.expires_at
               ) ORDER BY k.created_at DESC)
          FROM apikeys.keys k
         WHERE k.user_id = v_uid AND k.revoked_at IS NULL
    ), '[]'::jsonb);
END;
$$;

CREATE OR REPLACE FUNCTION public.kbve_api_key_revoke(p_id uuid)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    UPDATE apikeys.keys SET revoked_at = now()
     WHERE id = p_id AND user_id = v_uid AND revoked_at IS NULL;
    RETURN FOUND;
END;
$$;

ALTER FUNCTION public.kbve_api_key_resolve(text) OWNER TO postgres;
ALTER FUNCTION public.kbve_api_key_create(text, text[]) OWNER TO postgres;
ALTER FUNCTION public.kbve_api_key_list() OWNER TO postgres;
ALTER FUNCTION public.kbve_api_key_revoke(uuid) OWNER TO postgres;

REVOKE ALL ON FUNCTION public.kbve_api_key_resolve(text) FROM PUBLIC, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_api_key_resolve(text) TO anon;
REVOKE ALL ON FUNCTION public.kbve_api_key_create(text, text[]) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_api_key_create(text, text[]) TO authenticated;
REVOKE ALL ON FUNCTION public.kbve_api_key_list() FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_api_key_list() TO authenticated;
REVOKE ALL ON FUNCTION public.kbve_api_key_revoke(uuid) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_api_key_revoke(uuid) TO authenticated;

-- ===========================================
-- MAIL READS ADOPT KEYS (scope mail:read)
--
-- Same wrappers as 20260914120000 with apikeys.caller in place of
-- auth.uid(), and anon granted so a key can reach them. VOLATILE because
-- caller() may record last_used_at.
-- ===========================================

CREATE OR REPLACE FUNCTION public.herbmail_inbox_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.inbox_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_message_get(p_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.message_get(apikeys.caller('mail:read'), p_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_mailbox_stats()
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.mailbox_stats(apikeys.caller('mail:read'));
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.thread_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_get(
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.thread_get(apikeys.caller('mail:read'), p_thread_id, p_limit);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_friend_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.friend_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id);
END;
$$;

GRANT EXECUTE ON FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text) TO anon;
GRANT EXECUTE ON FUNCTION public.herbmail_message_get(uuid) TO anon;
GRANT EXECUTE ON FUNCTION public.herbmail_mailbox_stats() TO anon;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text) TO anon;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_get(uuid, integer) TO anon;
GRANT EXECUTE ON FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid) TO anon;

-- Fail the migration rather than ship a key table anyone can read.
DO $$
BEGIN
    IF NOT (SELECT relrowsecurity FROM pg_class WHERE oid = 'apikeys.keys'::regclass) THEN
        RAISE EXCEPTION 'apikeys.keys must have RLS enabled';
    END IF;
    IF has_table_privilege('anon', 'apikeys.keys', 'SELECT')
       OR has_table_privilege('authenticated', 'apikeys.keys', 'SELECT')
       OR has_table_privilege('service_role', 'apikeys.keys', 'SELECT') THEN
        RAISE EXCEPTION 'apikeys.keys must not be readable by an API role';
    END IF;
END
$$;

-- migrate:down

-- Put mail's reads back to session-only, exactly as 20260914120000 left them.

CREATE OR REPLACE FUNCTION public.herbmail_inbox_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
DECLARE v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000'; END IF;
    RETURN mail.inbox_list(v_uid, p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_message_get(p_id uuid)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
DECLARE v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000'; END IF;
    RETURN mail.message_get(v_uid, p_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_mailbox_stats()
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
DECLARE v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000'; END IF;
    RETURN mail.mailbox_stats(v_uid);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
DECLARE v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000'; END IF;
    RETURN mail.thread_list(v_uid, p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_get(
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
DECLARE v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000'; END IF;
    RETURN mail.thread_get(v_uid, p_thread_id, p_limit);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_friend_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
DECLARE v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000'; END IF;
    RETURN mail.friend_list(v_uid, p_limit, p_before, p_before_id);
END;
$$;

REVOKE EXECUTE ON FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text) FROM anon;
REVOKE EXECUTE ON FUNCTION public.herbmail_message_get(uuid) FROM anon;
REVOKE EXECUTE ON FUNCTION public.herbmail_mailbox_stats() FROM anon;
REVOKE EXECUTE ON FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text) FROM anon;
REVOKE EXECUTE ON FUNCTION public.herbmail_thread_get(uuid, integer) FROM anon;
REVOKE EXECUTE ON FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid) FROM anon;

DROP FUNCTION IF EXISTS public.kbve_api_key_revoke(uuid);
DROP FUNCTION IF EXISTS public.kbve_api_key_list();
DROP FUNCTION IF EXISTS public.kbve_api_key_create(text, text[]);
DROP FUNCTION IF EXISTS public.kbve_api_key_resolve(text);
DROP SCHEMA IF EXISTS apikeys CASCADE;
