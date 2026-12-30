-- migrate:up

-- ============================================================
-- DISCORDSH — what the SQL audit found outside ads.
--
-- A server that changes hands on verification drops the old owner's guild
-- tokens (their Vault secrets go by trigger), which the bot would otherwise
-- keep using for the new owner, and refunds their ads that have not started.
-- A review staff hid cannot be deleted and posted again to show.
-- service_put_bot edits only a bot, and only for a named owner.
-- A second active token for one service is refused with a message, not an error.
-- service_load_profile needs nothing service_role lacks, so it owns it.
--
-- Source of truth: schemas/sql/schema/discordsh/, schemas/sql/schema/vault/guild_tokens.sql
-- Audit: docs/plans/discordsh-sql-audit/README.md (section 5)
-- Depends on: 20261218204842_discordsh_ad_review
-- ============================================================

CREATE OR REPLACE FUNCTION discordsh.service_verify_server(
    p_server_id      TEXT,
    p_user_id        UUID,
    p_guild_owner_id TEXT,
    p_member_count   BIGINT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_discord_id TEXT;
    v_status     SMALLINT;
    v_owner      UUID;
    v_booking    TEXT;
BEGIN
    IF p_user_id IS NULL OR p_guild_owner_id IS NULL
       OR p_guild_owner_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid verification request.'::TEXT;
        RETURN;
    END IF;

    v_discord_id := profile.service_get_discord_provider_id(p_user_id);
    IF v_discord_id IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Sign in with Discord to verify a server.'::TEXT;
        RETURN;
    END IF;
    IF v_discord_id <> p_guild_owner_id THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Only the owner of this Discord server can verify it.'::TEXT;
        RETURN;
    END IF;

    SELECT l.status, l.owner_id INTO v_status, v_owner
      FROM discordsh.listings l
     WHERE l.listing_id = p_server_id AND l.kind = 'server'
       FOR UPDATE;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server not found.'::TEXT;
        RETURN;
    END IF;
    IF v_status = 4 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'This server is banned.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l
       SET owner_id    = p_user_id,
           verified_at = NOW(),
           status      = CASE WHEN l.status = 2 THEN 1 ELSE l.status END
     WHERE l.listing_id = p_server_id;

    IF v_owner IS DISTINCT FROM p_user_id THEN
        DELETE FROM discordsh.listing_hooks h WHERE h.listing_id = p_server_id;
        DELETE FROM discordsh.guild_tokens gt WHERE gt.server_id = p_server_id;
        FOR v_booking IN
            SELECT b.booking_id FROM discordsh.ad_bookings b
             WHERE b.listing_id = p_server_id
               AND b.buyer_id <> p_user_id
               AND b.status IN ('pending', 'approved')
               AND b.first_week > discordsh.ad_this_week()
             ORDER BY b.buyer_id, b.booking_id
        LOOP
            PERFORM discordsh.ad_close(v_booking, 'cancelled', 'The listing changed owner.');
        END LOOP;
    END IF;

    UPDATE discordsh.servers s
       SET member_count = coalesce(p_member_count, s.member_count)
     WHERE s.server_id = p_server_id;

    RETURN QUERY SELECT true, p_server_id, 'Server verified.'::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_delete_review(p_user_id UUID, p_listing_id TEXT)
RETURNS BOOLEAN
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    WITH gone AS (
        DELETE FROM discordsh.reviews r
         WHERE r.listing_id = p_listing_id AND r.user_id = p_user_id AND r.status <> 3
        RETURNING 1
    ), emptied AS (
        UPDATE discordsh.reviews r
           SET body = NULL, reply = NULL, reply_at = NULL, updated_at = NOW()
         WHERE r.listing_id = p_listing_id AND r.user_id = p_user_id AND r.status = 3
        RETURNING 1
    )
    SELECT EXISTS (SELECT 1 FROM gone) OR EXISTS (SELECT 1 FROM emptied)
$$;

CREATE OR REPLACE FUNCTION discordsh.service_put_bot(
    p_owner_id           UUID,
    p_bot_id             TEXT,
    p_name               TEXT,
    p_summary            TEXT,
    p_description        TEXT DEFAULT NULL,
    p_icon_url           TEXT DEFAULT NULL,
    p_banner_url         TEXT DEFAULT NULL,
    p_categories         SMALLINT[] DEFAULT '{}',
    p_tags               TEXT[] DEFAULT '{}',
    p_slug               TEXT DEFAULT NULL,
    p_language           TEXT DEFAULT NULL,
    p_invite_permissions BIGINT DEFAULT 0,
    p_prefix             TEXT DEFAULT NULL,
    p_support_invite     TEXT DEFAULT NULL,
    p_website_url        TEXT DEFAULT NULL,
    p_source_url         TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, bot_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_owner   UUID;
    v_kind    TEXT;
    v_pending INTEGER;
BEGIN
    IF p_bot_id IS NULL OR p_bot_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid bot ID format.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('submit:' || p_owner_id::text));

    SELECT l.owner_id, l.kind INTO v_owner, v_kind
      FROM discordsh.listings l
     WHERE l.listing_id = p_bot_id
       FOR UPDATE;

    IF FOUND AND (v_owner IS DISTINCT FROM p_owner_id OR v_kind <> 'bot') THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Bot already listed.'::TEXT;
        RETURN;
    END IF;

    IF NOT FOUND THEN
        SELECT count(*) INTO v_pending
          FROM discordsh.listings l
         WHERE l.owner_id = p_owner_id AND l.status = 2;
        IF v_pending >= 5 THEN
            RETURN QUERY SELECT false, NULL::TEXT,
                'Rate limit: max 5 pending submissions. Wait for review or remove a pending listing.'::TEXT;
            RETURN;
        END IF;

        INSERT INTO discordsh.listings (
            listing_id, kind, owner_id, slug, name, summary, description,
            icon_url, banner_url, categories, tags, language
        )
        VALUES (
            p_bot_id, 'bot', p_owner_id, p_slug, p_name, p_summary, p_description,
            p_icon_url, p_banner_url, coalesce(p_categories, '{}'), coalesce(p_tags, '{}'),
            nullif(lower(btrim(p_language)), '')
        );
        INSERT INTO discordsh.bots (
            bot_id, invite_permissions, prefix, support_invite, website_url, source_url
        )
        VALUES (
            p_bot_id, coalesce(p_invite_permissions, 0), p_prefix, p_support_invite,
            p_website_url, p_source_url
        );

        RETURN QUERY SELECT true, p_bot_id, 'Bot submitted. Staff will review it.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l
       SET slug        = coalesce(p_slug, l.slug),
           name        = p_name,
           summary     = p_summary,
           description = p_description,
           icon_url    = p_icon_url,
           banner_url  = p_banner_url,
           categories  = coalesce(p_categories, '{}'),
           tags        = coalesce(p_tags, '{}'),
           language    = nullif(lower(btrim(p_language)), '')
     WHERE l.listing_id = p_bot_id;
    UPDATE discordsh.bots b
       SET invite_permissions = coalesce(p_invite_permissions, 0),
           prefix             = p_prefix,
           support_invite     = p_support_invite,
           website_url        = p_website_url,
           source_url         = p_source_url
     WHERE b.bot_id = p_bot_id;

    RETURN QUERY SELECT true, p_bot_id, 'Bot updated.'::TEXT;

EXCEPTION
    WHEN check_violation OR not_null_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT, ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'That slug is already in use.'::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_set_guild_token(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_service     TEXT,
    p_token_name  TEXT,
    p_token_value TEXT,
    p_description TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, token_id UUID, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_vault_key        TEXT;
    v_secret_id        UUID;
    v_token_id         UUID;
    v_clean_token_name TEXT;
    v_clean_service    TEXT;
    v_token_count      INTEGER;
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'Access denied: service_role required';
    END IF;

    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    IF p_token_name IS NULL OR p_token_name !~ '^[a-z0-9_-]{3,64}$' THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Invalid token name. Use 3-64 lowercase chars: a-z, 0-9, underscore, dash.'::TEXT;
        RETURN;
    END IF;

    IF p_service IS NULL OR p_service !~ '^[a-z0-9_]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Invalid service name. Use 2-32 chars: lowercase a-z, 0-9, underscore.'::TEXT;
        RETURN;
    END IF;

    IF p_token_value IS NULL OR char_length(p_token_value) < 10 OR char_length(p_token_value) > 8000 THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Token value must be 10-8000 characters.'::TEXT;
        RETURN;
    END IF;

    IF p_description IS NOT NULL AND char_length(p_description) > 500 THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Description must be 500 characters or fewer.'::TEXT;
        RETURN;
    END IF;

    v_clean_token_name := lower(trim(p_token_name));
    v_clean_service    := lower(trim(p_service));

    IF NOT discordsh.verify_guild_owner(p_server_id, p_owner_id) THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Not the server owner.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('gvault:' || p_server_id));

    SELECT count(*) INTO v_token_count
    FROM discordsh.guild_tokens gt
    WHERE gt.server_id = p_server_id
      AND NOT (gt.service = v_clean_service AND gt.token_name = v_clean_token_name);

    IF v_token_count >= 10 THEN
        RETURN QUERY SELECT false, NULL::UUID,
            'Rate limit: max 10 tokens per guild.'::TEXT;
        RETURN;
    END IF;

    v_vault_key := format('guild/%s/tokens/%s/%s', p_server_id, v_clean_service, v_clean_token_name);

    BEGIN
        SELECT vault.create_secret(
            p_token_value,
            v_vault_key,
            format('Guild token: %s/%s for server %s', v_clean_service, v_clean_token_name, p_server_id)
        ) INTO v_secret_id;
    EXCEPTION
        WHEN unique_violation THEN
            SELECT id INTO v_secret_id FROM vault.secrets WHERE name = v_vault_key;
            PERFORM vault.update_secret(v_secret_id, p_token_value);
    END;

    INSERT INTO discordsh.guild_tokens (
        server_id, token_name, service, vault_key, description, is_active
    ) VALUES (
        p_server_id, v_clean_token_name, v_clean_service, v_vault_key, p_description, true
    )
    ON CONFLICT (server_id, service, token_name)
    DO UPDATE SET
        vault_key   = EXCLUDED.vault_key,
        description = EXCLUDED.description,
        is_active   = true
    RETURNING id INTO v_token_id;

    RETURN QUERY SELECT true, v_token_id, 'Guild token saved.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::UUID,
            ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::UUID,
            'This service already has an active token. Disable or delete it first.'::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_toggle_guild_token_status(
    p_owner_id  UUID,
    p_server_id TEXT,
    p_token_id  UUID,
    p_is_active BOOLEAN
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    -- Belt 3: Runtime role verification
    IF auth.role() <> 'service_role' THEN
        RETURN QUERY SELECT false, 'Access denied: service_role required.'::TEXT;
        RETURN;
    END IF;

    -- Belt 4: Verify guild ownership (also rejects banned servers)
    IF NOT discordsh.verify_guild_owner(p_server_id, p_owner_id) THEN
        RETURN QUERY SELECT false, 'Not the server owner.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.guild_tokens gt
    SET is_active = p_is_active
    WHERE gt.id = p_token_id
      AND gt.server_id = p_server_id;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Token not found or does not belong to this server.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY SELECT true,
        CASE WHEN p_is_active THEN 'Guild token enabled.' ELSE 'Guild token disabled.' END::TEXT;

EXCEPTION
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, 'This service already has an active token. Disable or delete it first.'::TEXT;
END;
$$;

ALTER FUNCTION discordsh.service_load_profile(BIGINT) OWNER TO service_role;

COMMENT ON FUNCTION discordsh.is_safe_url IS
    'URL validation: http or https, no whitespace/control chars, max 2048 chars';

-- migrate:down

CREATE OR REPLACE FUNCTION discordsh.service_verify_server(
    p_server_id      TEXT,
    p_user_id        UUID,
    p_guild_owner_id TEXT,
    p_member_count   BIGINT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, server_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_discord_id TEXT;
    v_status     SMALLINT;
    v_owner      UUID;
BEGIN
    IF p_user_id IS NULL OR p_guild_owner_id IS NULL
       OR p_guild_owner_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid verification request.'::TEXT;
        RETURN;
    END IF;

    v_discord_id := profile.service_get_discord_provider_id(p_user_id);
    IF v_discord_id IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Sign in with Discord to verify a server.'::TEXT;
        RETURN;
    END IF;
    IF v_discord_id <> p_guild_owner_id THEN
        RETURN QUERY SELECT false, NULL::TEXT,
            'Only the owner of this Discord server can verify it.'::TEXT;
        RETURN;
    END IF;

    SELECT l.status, l.owner_id INTO v_status, v_owner
      FROM discordsh.listings l
     WHERE l.listing_id = p_server_id AND l.kind = 'server'
       FOR UPDATE;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Server not found.'::TEXT;
        RETURN;
    END IF;
    IF v_status = 4 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'This server is banned.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l
       SET owner_id    = p_user_id,
           verified_at = NOW(),
           status      = CASE WHEN l.status = 2 THEN 1 ELSE l.status END
     WHERE l.listing_id = p_server_id;

    IF v_owner IS DISTINCT FROM p_user_id THEN
        DELETE FROM discordsh.listing_hooks h WHERE h.listing_id = p_server_id;
    END IF;

    UPDATE discordsh.servers s
       SET member_count = coalesce(p_member_count, s.member_count)
     WHERE s.server_id = p_server_id;

    RETURN QUERY SELECT true, p_server_id, 'Server verified.'::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_delete_review(p_user_id UUID, p_listing_id TEXT)
RETURNS BOOLEAN
LANGUAGE sql
SECURITY DEFINER
SET search_path = ''
AS $$
    WITH gone AS (
        DELETE FROM discordsh.reviews r
         WHERE r.listing_id = p_listing_id AND r.user_id = p_user_id
        RETURNING 1
    )
    SELECT EXISTS (SELECT 1 FROM gone)
$$;

CREATE OR REPLACE FUNCTION discordsh.service_put_bot(
    p_owner_id           UUID,
    p_bot_id             TEXT,
    p_name               TEXT,
    p_summary            TEXT,
    p_description        TEXT DEFAULT NULL,
    p_icon_url           TEXT DEFAULT NULL,
    p_banner_url         TEXT DEFAULT NULL,
    p_categories         SMALLINT[] DEFAULT '{}',
    p_tags               TEXT[] DEFAULT '{}',
    p_slug               TEXT DEFAULT NULL,
    p_language           TEXT DEFAULT NULL,
    p_invite_permissions BIGINT DEFAULT 0,
    p_prefix             TEXT DEFAULT NULL,
    p_support_invite     TEXT DEFAULT NULL,
    p_website_url        TEXT DEFAULT NULL,
    p_source_url         TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, bot_id TEXT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_owner   UUID;
    v_pending INTEGER;
BEGIN
    IF p_bot_id IS NULL OR p_bot_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Invalid bot ID format.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('submit:' || p_owner_id::text));

    SELECT l.owner_id INTO v_owner
      FROM discordsh.listings l
     WHERE l.listing_id = p_bot_id
       FOR UPDATE;

    IF FOUND AND v_owner <> p_owner_id THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'Bot already listed.'::TEXT;
        RETURN;
    END IF;

    IF NOT FOUND THEN
        SELECT count(*) INTO v_pending
          FROM discordsh.listings l
         WHERE l.owner_id = p_owner_id AND l.status = 2;
        IF v_pending >= 5 THEN
            RETURN QUERY SELECT false, NULL::TEXT,
                'Rate limit: max 5 pending submissions. Wait for review or remove a pending listing.'::TEXT;
            RETURN;
        END IF;

        INSERT INTO discordsh.listings (
            listing_id, kind, owner_id, slug, name, summary, description,
            icon_url, banner_url, categories, tags, language
        )
        VALUES (
            p_bot_id, 'bot', p_owner_id, p_slug, p_name, p_summary, p_description,
            p_icon_url, p_banner_url, coalesce(p_categories, '{}'), coalesce(p_tags, '{}'),
            nullif(lower(btrim(p_language)), '')
        );
        INSERT INTO discordsh.bots (
            bot_id, invite_permissions, prefix, support_invite, website_url, source_url
        )
        VALUES (
            p_bot_id, coalesce(p_invite_permissions, 0), p_prefix, p_support_invite,
            p_website_url, p_source_url
        );

        RETURN QUERY SELECT true, p_bot_id, 'Bot submitted. Staff will review it.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.listings l
       SET slug        = coalesce(p_slug, l.slug),
           name        = p_name,
           summary     = p_summary,
           description = p_description,
           icon_url    = p_icon_url,
           banner_url  = p_banner_url,
           categories  = coalesce(p_categories, '{}'),
           tags        = coalesce(p_tags, '{}'),
           language    = nullif(lower(btrim(p_language)), '')
     WHERE l.listing_id = p_bot_id;
    UPDATE discordsh.bots b
       SET invite_permissions = coalesce(p_invite_permissions, 0),
           prefix             = p_prefix,
           support_invite     = p_support_invite,
           website_url        = p_website_url,
           source_url         = p_source_url
     WHERE b.bot_id = p_bot_id;

    RETURN QUERY SELECT true, p_bot_id, 'Bot updated.'::TEXT;

EXCEPTION
    WHEN check_violation OR not_null_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT, ('Validation failed: ' || SQLERRM)::TEXT;
    WHEN unique_violation THEN
        RETURN QUERY SELECT false, NULL::TEXT, 'That slug is already in use.'::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_set_guild_token(
    p_owner_id    UUID,
    p_server_id   TEXT,
    p_service     TEXT,
    p_token_name  TEXT,
    p_token_value TEXT,
    p_description TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, token_id UUID, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_vault_key        TEXT;
    v_secret_id        UUID;
    v_token_id         UUID;
    v_clean_token_name TEXT;
    v_clean_service    TEXT;
    v_token_count      INTEGER;
BEGIN
    IF auth.role() <> 'service_role' THEN
        RAISE EXCEPTION 'Access denied: service_role required';
    END IF;

    IF p_server_id IS NULL OR p_server_id !~ '^\d{17,20}$' THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Invalid server ID format.'::TEXT;
        RETURN;
    END IF;

    IF p_token_name IS NULL OR p_token_name !~ '^[a-z0-9_-]{3,64}$' THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Invalid token name. Use 3-64 lowercase chars: a-z, 0-9, underscore, dash.'::TEXT;
        RETURN;
    END IF;

    IF p_service IS NULL OR p_service !~ '^[a-z0-9_]{2,32}$' THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Invalid service name. Use 2-32 chars: lowercase a-z, 0-9, underscore.'::TEXT;
        RETURN;
    END IF;

    IF p_token_value IS NULL OR char_length(p_token_value) < 10 OR char_length(p_token_value) > 8000 THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Token value must be 10-8000 characters.'::TEXT;
        RETURN;
    END IF;

    IF p_description IS NOT NULL AND char_length(p_description) > 500 THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Description must be 500 characters or fewer.'::TEXT;
        RETURN;
    END IF;

    v_clean_token_name := lower(trim(p_token_name));
    v_clean_service    := lower(trim(p_service));

    IF NOT discordsh.verify_guild_owner(p_server_id, p_owner_id) THEN
        RETURN QUERY SELECT false, NULL::UUID, 'Not the server owner.'::TEXT;
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtext('gvault:' || p_server_id));

    SELECT count(*) INTO v_token_count
    FROM discordsh.guild_tokens gt
    WHERE gt.server_id = p_server_id
      AND NOT (gt.service = v_clean_service AND gt.token_name = v_clean_token_name);

    IF v_token_count >= 10 THEN
        RETURN QUERY SELECT false, NULL::UUID,
            'Rate limit: max 10 tokens per guild.'::TEXT;
        RETURN;
    END IF;

    v_vault_key := format('guild/%s/tokens/%s/%s', p_server_id, v_clean_service, v_clean_token_name);

    BEGIN
        SELECT vault.create_secret(
            p_token_value,
            v_vault_key,
            format('Guild token: %s/%s for server %s', v_clean_service, v_clean_token_name, p_server_id)
        ) INTO v_secret_id;
    EXCEPTION
        WHEN unique_violation THEN
            SELECT id INTO v_secret_id FROM vault.secrets WHERE name = v_vault_key;
            PERFORM vault.update_secret(v_secret_id, p_token_value);
    END;

    INSERT INTO discordsh.guild_tokens (
        server_id, token_name, service, vault_key, description, is_active
    ) VALUES (
        p_server_id, v_clean_token_name, v_clean_service, v_vault_key, p_description, true
    )
    ON CONFLICT (server_id, service, token_name)
    DO UPDATE SET
        vault_key   = EXCLUDED.vault_key,
        description = EXCLUDED.description,
        is_active   = true
    RETURNING id INTO v_token_id;

    RETURN QUERY SELECT true, v_token_id, 'Guild token saved.'::TEXT;

EXCEPTION
    WHEN check_violation THEN
        RETURN QUERY SELECT false, NULL::UUID,
            ('Validation failed: ' || SQLERRM)::TEXT;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_toggle_guild_token_status(
    p_owner_id  UUID,
    p_server_id TEXT,
    p_token_id  UUID,
    p_is_active BOOLEAN
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    -- Belt 3: Runtime role verification
    IF auth.role() <> 'service_role' THEN
        RETURN QUERY SELECT false, 'Access denied: service_role required.'::TEXT;
        RETURN;
    END IF;

    -- Belt 4: Verify guild ownership (also rejects banned servers)
    IF NOT discordsh.verify_guild_owner(p_server_id, p_owner_id) THEN
        RETURN QUERY SELECT false, 'Not the server owner.'::TEXT;
        RETURN;
    END IF;

    UPDATE discordsh.guild_tokens gt
    SET is_active = p_is_active
    WHERE gt.id = p_token_id
      AND gt.server_id = p_server_id;

    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Token not found or does not belong to this server.'::TEXT;
        RETURN;
    END IF;

    RETURN QUERY SELECT true,
        CASE WHEN p_is_active THEN 'Guild token enabled.' ELSE 'Guild token disabled.' END::TEXT;
END;
$$;

ALTER FUNCTION discordsh.service_load_profile(BIGINT) OWNER TO postgres;

COMMENT ON FUNCTION discordsh.is_safe_url IS
    'URL validation: https required, no whitespace/control chars, max 2048 chars';
