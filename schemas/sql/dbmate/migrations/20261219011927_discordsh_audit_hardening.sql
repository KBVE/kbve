-- migrate:up

-- The discordsh audit's findings D2 to D6 (docs/plans/discordsh-sql-audit).

-- D6: nothing calls these. The proxy_* lost their callers in 20261119100000,
-- and the owner token read never had one. service_load_profile_by_auth and
-- service_link_auth stay for the cross-door plan in apps/discordsh/SQL_DUNGEON.md.
DROP FUNCTION discordsh.service_get_guild_token(UUID, TEXT, UUID);
DROP FUNCTION discordsh.proxy_cast_vote(TEXT);
DROP FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT);
DROP FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT);

COMMENT ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) IS
    'Internal: submit a server listing with rate limit (max 5 pending per user).';
COMMENT ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) IS
    'Internal: update server display fields with full validation. Verifies ownership.';
COMMENT ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) IS
    'Internal: cast a vote for a server or bot listing with 12h per-listing cooldown + 50/day global cap. Advisory-locked.';

-- D3: auth.role() is NULL without a JWT, and NULL <> 'service_role' is not true.
DO $$
DECLARE
    f   TEXT;
    def TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.service_set_guild_token(UUID, TEXT, TEXT, TEXT, TEXT, TEXT)',
        'discordsh.service_list_guild_tokens(UUID, TEXT)',
        'discordsh.service_delete_guild_token(UUID, TEXT, UUID)',
        'discordsh.service_toggle_guild_token_status(UUID, TEXT, UUID, BOOLEAN)',
        'public.bot_get_guild_token(TEXT, TEXT)'
    ] LOOP
        def := pg_get_functiondef(f::regprocedure);
        IF def NOT LIKE '%auth.role() <> ''service_role''%' THEN
            RAISE EXCEPTION '% has no role guard to change', f;
        END IF;
        EXECUTE replace(def, 'auth.role() <> ''service_role''', 'auth.role() IS DISTINCT FROM ''service_role''');
    END LOOP;
END;
$$;

-- D4: a banned listing's tokens are not served.
CREATE OR REPLACE FUNCTION discordsh.bot_get_guild_token(p_server_id text, p_service text)
 RETURNS text
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_server_id   TEXT;
    v_service     TEXT;
    v_vault_key   TEXT;
    v_token_value TEXT;
BEGIN
    -- service_role only
    IF auth.role() IS DISTINCT FROM 'service_role' THEN
        RAISE EXCEPTION 'Access denied: service_role required';
    END IF;

    -- Normalize inputs before validation
    v_server_id := btrim(p_server_id);
    v_service   := lower(btrim(p_service));

    -- Validate server_id format (Discord snowflake)
    IF v_server_id IS NULL OR v_server_id !~ '^\d{17,20}$' THEN
        RAISE EXCEPTION 'Invalid server ID format';
    END IF;

    -- Validate service format
    IF v_service IS NULL OR v_service !~ '^[a-z0-9_]{2,32}$' THEN
        RAISE EXCEPTION 'Invalid service name format';
    END IF;

    -- Find the active token for this guild + service.
    -- With the partial unique index guild_tokens_one_active_per_service,
    -- at most one row matches. ORDER BY + LIMIT 1 kept as defensive
    -- fallback with deterministic tie-breaker on PK. A banned listing's
    -- tokens are not served, as verify_guild_owner refuses its owner.
    SELECT gt.vault_key
    INTO v_vault_key
    FROM discordsh.guild_tokens AS gt
    WHERE gt.server_id = v_server_id
      AND gt.service   = v_service
      AND gt.is_active = TRUE
      AND NOT EXISTS (
          SELECT 1 FROM discordsh.listings l
           WHERE l.listing_id = gt.server_id AND l.status = 4
      )
    ORDER BY gt.created_at DESC, gt.id DESC
    LIMIT 1;

    IF NOT FOUND THEN
        RETURN NULL;
    END IF;

    -- Decrypt from vault — broken reference is exceptional
    SELECT ds.decrypted_secret
    INTO v_token_value
    FROM vault.decrypted_secrets AS ds
    WHERE ds.name = v_vault_key;

    IF NOT FOUND THEN
        RAISE EXCEPTION
            'Active guild token exists for server_id=% and service=%, but vault secret % is missing',
            v_server_id, v_service, v_vault_key;
    END IF;

    RETURN v_token_value;
END;
$function$;

-- D2: C1 controls and U+061C are refused as the comment above it says.
-- No live row holds one (checked on the standby 2026-12-18).
CREATE OR REPLACE FUNCTION discordsh.is_safe_text(txt text)
 RETURNS boolean
 LANGUAGE plpgsql
 IMMUTABLE
 SET search_path TO ''
AS $function$
BEGIN
    IF txt IS NULL THEN RETURN true; END IF;
    IF btrim(txt) = '' THEN RETURN false; END IF;
    IF txt ~ E'[\\x00-\\x08\\x0B\\x0C\\x0E-\\x1F\\x7F-\\x9F]' THEN RETURN false; END IF;
    IF txt ~ E'[\\u200B\\u200C\\u200D\\u200E\\u200F\\u202A\\u202B\\u202C\\u202D\\u202E\\uFEFF\\u2060\\u2066\\u2067\\u2068\\u2069\\u061C]' THEN RETURN false; END IF;
    RETURN true;
END;
$function$;

-- D5: the moderation log is append-only. A deleted listing or user still
-- nulls its key through the foreign key.
CREATE FUNCTION discordsh.trg_moderation_log_append_only()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND pg_catalog.pg_trigger_depth() > 1
       AND (NEW.log_id, NEW.action, NEW.detail, NEW.created_at)
           IS NOT DISTINCT FROM (OLD.log_id, OLD.action, OLD.detail, OLD.created_at)
       AND (NEW.listing_id IS NULL OR NEW.listing_id = OLD.listing_id)
       AND (NEW.actor_id IS NULL OR NEW.actor_id = OLD.actor_id) THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'discordsh.moderation_log is append-only'
        USING ERRCODE = '23514';
END;
$$;

REVOKE ALL ON FUNCTION discordsh.trg_moderation_log_append_only() FROM PUBLIC, anon, authenticated;
ALTER FUNCTION discordsh.trg_moderation_log_append_only() OWNER TO service_role;

CREATE TRIGGER trg_discordsh_moderation_log_append_only
    BEFORE UPDATE OR DELETE ON discordsh.moderation_log
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_moderation_log_append_only();

REVOKE UPDATE, DELETE, TRUNCATE ON discordsh.moderation_log FROM service_role;

-- migrate:down

GRANT UPDATE, DELETE, TRUNCATE ON discordsh.moderation_log TO service_role;
DROP TRIGGER trg_discordsh_moderation_log_append_only ON discordsh.moderation_log;
DROP FUNCTION discordsh.trg_moderation_log_append_only();

CREATE OR REPLACE FUNCTION discordsh.is_safe_text(txt text)
 RETURNS boolean
 LANGUAGE plpgsql
 IMMUTABLE
 SET search_path TO ''
AS $function$
BEGIN
    IF txt IS NULL THEN RETURN true; END IF;
    IF btrim(txt) = '' THEN RETURN false; END IF;
    IF txt ~ E'[\\x00-\\x08\\x0B\\x0C\\x0E-\\x1F\\x7F]' THEN RETURN false; END IF;
    IF txt ~ E'[\\u200B\\u200C\\u200D\\u200E\\u200F\\u202A\\u202B\\u202C\\u202D\\u202E\\uFEFF\\u2060\\u2066\\u2067\\u2068\\u2069]' THEN RETURN false; END IF;
    RETURN true;
END;
$function$;

CREATE OR REPLACE FUNCTION discordsh.bot_get_guild_token(p_server_id text, p_service text)
 RETURNS text
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_server_id   TEXT;
    v_service     TEXT;
    v_vault_key   TEXT;
    v_token_value TEXT;
BEGIN
    -- service_role only
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'Access denied: service_role required';
    END IF;

    -- Normalize inputs before validation
    v_server_id := btrim(p_server_id);
    v_service   := lower(btrim(p_service));

    -- Validate server_id format (Discord snowflake)
    IF v_server_id IS NULL OR v_server_id !~ '^\d{17,20}$' THEN
        RAISE EXCEPTION 'Invalid server ID format';
    END IF;

    -- Validate service format
    IF v_service IS NULL OR v_service !~ '^[a-z0-9_]{2,32}$' THEN
        RAISE EXCEPTION 'Invalid service name format';
    END IF;

    -- Find the active token for this guild + service.
    -- With the partial unique index guild_tokens_one_active_per_service,
    -- at most one row matches. ORDER BY + LIMIT 1 kept as defensive
    -- fallback with deterministic tie-breaker on PK.
    SELECT gt.vault_key
    INTO v_vault_key
    FROM discordsh.guild_tokens AS gt
    WHERE gt.server_id = v_server_id
      AND gt.service   = v_service
      AND gt.is_active = TRUE
    ORDER BY gt.created_at DESC, gt.id DESC
    LIMIT 1;

    IF NOT FOUND THEN
        RETURN NULL;
    END IF;

    -- Decrypt from vault — broken reference is exceptional
    SELECT ds.decrypted_secret
    INTO v_token_value
    FROM vault.decrypted_secrets AS ds
    WHERE ds.name = v_vault_key;

    IF NOT FOUND THEN
        RAISE EXCEPTION
            'Active guild token exists for server_id=% and service=%, but vault secret % is missing',
            v_server_id, v_service, v_vault_key;
    END IF;

    RETURN v_token_value;
END;
$function$;

DO $$
DECLARE
    f   TEXT;
    def TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.service_set_guild_token(UUID, TEXT, TEXT, TEXT, TEXT, TEXT)',
        'discordsh.service_list_guild_tokens(UUID, TEXT)',
        'discordsh.service_delete_guild_token(UUID, TEXT, UUID)',
        'discordsh.service_toggle_guild_token_status(UUID, TEXT, UUID, BOOLEAN)',
        'public.bot_get_guild_token(TEXT, TEXT)'
    ] LOOP
        def := pg_get_functiondef(f::regprocedure);
        IF def NOT LIKE '%auth.role() IS DISTINCT FROM ''service_role''%' THEN
            RAISE EXCEPTION '% has no role guard to change', f;
        END IF;
        EXECUTE replace(def, 'auth.role() IS DISTINCT FROM ''service_role''', 'auth.role() <> ''service_role''');
    END LOOP;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_get_guild_token(p_owner_id uuid, p_server_id text, p_token_id uuid)
 RETURNS text
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_vault_key    TEXT;
    v_token_value  TEXT;
BEGIN
    -- Belt 3: Runtime role verification
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'Access denied: service_role required';
    END IF;

    -- Belt 4: Verify guild ownership (also rejects banned servers)
    IF NOT discordsh.verify_guild_owner(p_server_id, p_owner_id) THEN
        RAISE EXCEPTION 'Not the server owner.';
    END IF;

    -- Get vault key and validate token belongs to server
    SELECT gt.vault_key INTO v_vault_key
    FROM discordsh.guild_tokens gt
    WHERE gt.id = p_token_id
      AND gt.server_id = p_server_id
      AND gt.is_active = true;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Token not found, inactive, or does not belong to this server.';
    END IF;

    -- Get decrypted token from vault
    SELECT ds.decrypted_secret INTO v_token_value
    FROM vault.decrypted_secrets ds
    WHERE ds.name = v_vault_key;

    IF v_token_value IS NULL THEN
        RAISE EXCEPTION 'Token value not found in vault.';
    END IF;

    RETURN v_token_value;
END;
$function$;

ALTER FUNCTION discordsh.service_get_guild_token(UUID, TEXT, UUID) OWNER TO postgres;
REVOKE ALL ON FUNCTION discordsh.service_get_guild_token(UUID, TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_get_guild_token(UUID, TEXT, UUID) TO service_role;
COMMENT ON FUNCTION discordsh.service_get_guild_token(UUID, TEXT, UUID) IS 'Retrieve decrypted guild token. Verifies ownership. service_role only — tokens never reach the browser.';

CREATE OR REPLACE FUNCTION discordsh.proxy_cast_vote(p_listing_id text)
 RETURNS TABLE(success boolean, vote_id text, message text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    IF p_listing_id IS NULL OR p_listing_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid listing ID format.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_cast_vote(p_listing_id, v_uid);
END;
$function$;

ALTER FUNCTION discordsh.proxy_cast_vote(TEXT) OWNER TO service_role;
REVOKE ALL ON FUNCTION discordsh.proxy_cast_vote(TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.proxy_cast_vote(TEXT) TO service_role;
COMMENT ON FUNCTION discordsh.proxy_cast_vote(TEXT) IS 'Public: cast a vote for a server or bot listing. Validates input, derives user from JWT. Rate-limited.';

CREATE OR REPLACE FUNCTION discordsh.proxy_submit_server(p_server_id text, p_name text, p_summary text, p_invite_code text, p_description text DEFAULT NULL::text, p_icon_url text DEFAULT NULL::text, p_banner_url text DEFAULT NULL::text, p_categories smallint[] DEFAULT '{}'::smallint[], p_tags text[] DEFAULT '{}'::text[], p_slug text DEFAULT NULL::text)
 RETURNS TABLE(success boolean, server_id text, message text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_submit_server(
        v_uid, p_server_id, p_name, p_summary, p_invite_code,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags, p_slug
    );
END;
$function$;

ALTER FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) OWNER TO service_role;
REVOKE ALL ON FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) TO service_role;
COMMENT ON FUNCTION discordsh.proxy_submit_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) IS 'Public: submit a server for review. Derives owner from JWT. Rate-limited to 5 pending.';

CREATE OR REPLACE FUNCTION discordsh.proxy_update_server(p_server_id text, p_name text, p_summary text, p_invite_code text, p_description text DEFAULT NULL::text, p_icon_url text DEFAULT NULL::text, p_banner_url text DEFAULT NULL::text, p_categories smallint[] DEFAULT '{}'::smallint[], p_tags text[] DEFAULT '{}'::text[], p_slug text DEFAULT NULL::text)
 RETURNS TABLE(success boolean, server_id text, message text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_uid UUID;
BEGIN
    v_uid := auth.uid();
    IF v_uid IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Not authenticated.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT * FROM discordsh.service_update_server(
        v_uid, p_server_id, p_name, p_summary, p_invite_code,
        p_description, p_icon_url, p_banner_url, p_categories, p_tags, p_slug
    );
END;
$function$;

ALTER FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) OWNER TO service_role;
REVOKE ALL ON FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) TO service_role;
COMMENT ON FUNCTION discordsh.proxy_update_server(TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) IS 'Public: update server display fields. Derives owner from JWT. Validates inputs and ownership.';

COMMENT ON FUNCTION discordsh.service_submit_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) IS
    'Internal: submit a server listing with rate limit (max 5 pending per user). Called by proxy_submit_server.';
COMMENT ON FUNCTION discordsh.service_update_server(UUID, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, SMALLINT[], TEXT[], TEXT) IS
    'Internal: update server display fields with full validation. Verifies ownership. Called by proxy_update_server.';
COMMENT ON FUNCTION discordsh.service_cast_vote(TEXT, UUID) IS
    'Internal: cast a vote for a server or bot listing with 12h per-listing cooldown + 50/day global cap. Advisory-locked. Called by proxy_cast_vote.';
