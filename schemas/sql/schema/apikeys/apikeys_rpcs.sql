-- apikeys RPCs (mirror of 20261120010000_apikeys_schema_init, 20261126194127_apikeys_ops_read_scope, 20261216111035_apikeys_ops_run_scope)
--
-- apikeys.caller(scope) is the identity any key-aware RPC asks for: the
-- session's user if there is one, else the owner of the key in the
-- x-kbve-key header, if it is live and carries the scope. 28000 when there is
-- no identity, 42501 when the key lacks the scope (both 403 from PostgREST for
-- anon; read the SQLSTATE). Management is session-only.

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
    IF p_scope IS NULL OR NOT (p_scope = ANY (v_row.scopes)) THEN
        RAISE EXCEPTION 'api key lacks scope %', p_scope USING ERRCODE = '42501';
    END IF;

    -- DASHBOARD_VIEW (0x100) or superadmin, asked on every resolve.
    IF p_scope = 'ops:read' AND NOT authz.has_permission(v_row.user_id, x'00000100'::int) THEN
        RAISE EXCEPTION 'api key owner lacks dashboard access' USING ERRCODE = '42501';
    END IF;
    -- DASHBOARD_MANAGE (0x200) or superadmin, asked on every resolve.
    IF p_scope = 'ops:run' AND NOT authz.has_permission(v_row.user_id, x'00000200'::int) THEN
        RAISE EXCEPTION 'api key owner lacks dashboard manage' USING ERRCODE = '42501';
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
        -- A session holds ops:read only as DASHBOARD_VIEW (0x100) staff, as a key's owner must.
        IF p_scope = 'ops:read' AND NOT authz.has_permission(v_uid, x'00000100'::int) THEN
            RAISE EXCEPTION 'lacks dashboard access' USING ERRCODE = '42501';
        END IF;
        -- And ops:run only as DASHBOARD_MANAGE (0x200) staff.
        IF p_scope = 'ops:run' AND NOT authz.has_permission(v_uid, x'00000200'::int) THEN
            RAISE EXCEPTION 'lacks dashboard manage' USING ERRCODE = '42501';
        END IF;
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
    -- DASHBOARD_VIEW (0x100) or superadmin.
    IF 'ops:read' = ANY (p_scopes) AND NOT authz.has_permission(v_uid, x'00000100'::int) THEN
        RAISE EXCEPTION 'ops:read is for staff with dashboard access' USING ERRCODE = '42501';
    END IF;
    -- DASHBOARD_MANAGE (0x200) or superadmin.
    IF 'ops:run' = ANY (p_scopes) AND NOT authz.has_permission(v_uid, x'00000200'::int) THEN
        RAISE EXCEPTION 'ops:run is for staff who manage the dashboard' USING ERRCODE = '42501';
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
