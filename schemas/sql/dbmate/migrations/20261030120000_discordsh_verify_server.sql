-- migrate:up

-- ============================================================
-- DISCORDSH — a server listing is confirmed by Discord itself.
--
-- kbve-ballot asks Discord, as our bot, who owns the guild and passes
-- that snowflake here with the caller. The caller must be that Discord
-- account (auth.identities, by way of profile.service_get_discord_provider_id).
-- Discord is the authority, so a confirmed owner takes the listing over
-- from whoever claimed it first: a guild id is the key, and a claim alone
-- would otherwise hold it from its real owner for good.
--
-- A pending listing goes live when confirmed; a hidden or banned one keeps
-- its status. member_count comes from the same Discord answer.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_servers.sql
-- Depends on: 20261028120000
-- ============================================================

CREATE FUNCTION discordsh.service_verify_server(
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

    SELECT l.status INTO v_status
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

    UPDATE discordsh.servers s
       SET member_count = coalesce(p_member_count, s.member_count)
     WHERE s.server_id = p_server_id;

    RETURN QUERY SELECT true, p_server_id, 'Server verified.'::TEXT;
END;
$$;

COMMENT ON FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT) IS
    'Internal: confirm the caller owns the guild Discord says they own, take the listing over and set it live. Called by kbve-ballot.';

REVOKE ALL ON FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)
    TO service_role;
ALTER FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)
    OWNER TO service_role;

-- migrate:down

DROP FUNCTION discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT);
