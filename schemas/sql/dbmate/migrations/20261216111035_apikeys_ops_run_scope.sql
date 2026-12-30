-- migrate:up

-- ops:run lets a key play an allowlisted pipeline schedule through
-- dashboard-proxy (#317). As with ops:read, these functions are the only gate:
-- the owner must hold DASHBOARD_MANAGE when the key is made and on every resolve.
ALTER TABLE apikeys.keys DROP CONSTRAINT keys_scopes_check;
ALTER TABLE apikeys.keys ADD CONSTRAINT keys_scopes_check CHECK (
    cardinality(scopes) > 0
    AND scopes <@ ARRAY[
        'mail:read', 'mail:send', 'ops:read', 'ops:run',
        'forum:write', 'wallet:read', 'profile:read'
    ]::text[]
);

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

-- migrate:down

-- The constraint stays wide, as in 20261126201125's down: a narrowed one would
-- refuse the UPDATE below. Create refuses ops:run, a key holding it is revoked
-- with its row otherwise untouched, and lookup and caller go back to
-- 20261126194127's, which hold no ops:run check of their own.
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
    IF 'ops:run' = ANY (p_scopes) THEN
        RAISE EXCEPTION 'ops:run is withdrawn' USING ERRCODE = '42501';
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

    -- At most once a minute, and never in a read-only transaction (a GET).
    IF (v_row.last_used_at IS NULL OR v_row.last_used_at < now() - interval '1 minute')
       AND current_setting('transaction_read_only') = 'off' THEN
        UPDATE apikeys.keys SET last_used_at = now() WHERE id = v_row.id;
    END IF;

    RETURN v_row;
END;
$$;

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
        RETURN v_uid;
    END IF;
    RETURN (apikeys.lookup(p_scope)).user_id;
END;
$$;

UPDATE apikeys.keys
   SET revoked_at = now()
 WHERE revoked_at IS NULL
   AND 'ops:run' = ANY (scopes);
