-- migrate:up

-- Forum, wallet and profile accept account keys (#168). Each service checks
-- the scope itself before writing with its service role; staff routes refuse
-- keys whatever the owner is.
ALTER TABLE apikeys.keys DROP CONSTRAINT keys_scopes_check;
ALTER TABLE apikeys.keys ADD CONSTRAINT keys_scopes_check CHECK (
    cardinality(scopes) > 0
    AND scopes <@ ARRAY[
        'mail:read', 'mail:send', 'ops:read',
        'forum:write', 'wallet:read', 'profile:read'
    ]::text[]
);

-- As 20261126194127 left it, so an up after a down drops the down's refusal.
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

-- migrate:down

-- As 20261126194127's down: the constraint stays wide, since a narrowed one
-- would refuse the UPDATE below. Create refuses the withdrawn scopes instead,
-- and a key holding one is revoked, its row otherwise untouched.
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
    IF p_scopes && ARRAY['forum:write', 'wallet:read', 'profile:read']::text[] THEN
        RAISE EXCEPTION 'forum, wallet and profile scopes are withdrawn' USING ERRCODE = '42501';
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

UPDATE apikeys.keys
   SET revoked_at = now()
 WHERE revoked_at IS NULL
   AND scopes && ARRAY['forum:write', 'wallet:read', 'profile:read']::text[];
