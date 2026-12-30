-- migrate:up

-- Round 3 of docs/plans/sql-migration-audit.
--
-- A free name needed only a listing of its claimant's, and anyone can submit
-- any guild id, so unverified server listings let one account hold free names
-- for guilds it does not own. A free name now needs the server to be verified
-- before it can be claimed for it or pointed at it. Bot listings have no
-- verification yet, so they keep the old rule; names already pointing at an
-- unverified server keep pointing there.
--
-- Verifying a server hands it to its Discord owner but kept the claimant's
-- webhook and secret, so votes, voter ids among them, kept going to the
-- claimant. The hook goes with the change of owner; the new owner's first
-- look makes a fresh secret.

CREATE OR REPLACE FUNCTION discordsh.service_vanity_claim(
    p_user_id    UUID,
    p_name       TEXT,
    p_listing_id TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, name TEXT, paid_until TIMESTAMPTZ, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name    TEXT := lower(btrim(coalesce(p_name, '')));
    v_problem TEXT := discordsh.vanity_problem(v_name);
    v_rent    BIGINT;
    v_account UUID;
    v_until   TIMESTAMPTZ;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'Sign in to claim a name.';
        RETURN;
    END IF;
    IF v_problem IS NOT NULL THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, v_problem;
        RETURN;
    END IF;
    -- The holder's lock before the name's, everywhere both are taken.
    PERFORM pg_advisory_xact_lock(hashtextextended('discordsh_vanity_user:' || p_user_id::text, 0));
    PERFORM discordsh.vanity_lock(v_name);
    IF discordsh.vanity_taken(v_name) THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name is taken.';
        RETURN;
    END IF;
    IF (SELECT count(*) FROM inventory.item i
          JOIN wallet.account a ON a.id = i.owner_account
         WHERE i.kind = 'discordsh_vanity' AND i.state IN ('held', 'listing_escrow')
           AND a.kind = 'user' AND a.user_id = p_user_id) >= 10 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            'You hold 10 names, the most one account can claim.';
        RETURN;
    END IF;
    v_rent := discordsh.vanity_rent(v_name);
    IF v_rent = 0 AND p_listing_id IS NULL THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            'A free name has to point at one of your live listings.';
        RETURN;
    END IF;
    IF v_rent = 0 AND (SELECT count(*) FROM inventory.item i
          JOIN wallet.account a ON a.id = i.owner_account
         WHERE i.kind = 'discordsh_vanity' AND i.state IN ('held', 'listing_escrow')
           AND a.kind = 'user' AND a.user_id = p_user_id
           AND discordsh.vanity_rent(i.ref) = 0) >= discordsh.vanity_free_cap() THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('You hold %s free names, the most one account can claim.',
                   discordsh.vanity_free_cap());
        RETURN;
    END IF;
    IF p_listing_id IS NOT NULL AND NOT discordsh.vanity_can_point(p_user_id, p_listing_id) THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That listing is not yours.';
        RETURN;
    END IF;

    IF v_rent = 0 AND EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.kind = 'server' AND l.verified_at IS NULL
    ) THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            'Verify that server before pointing a free name at it.';
        RETURN;
    END IF;

    v_account := wallet.ensure_user_account(p_user_id);
    IF v_rent = 0 THEN
        PERFORM discordsh.vanity_mint(v_account, v_name, jsonb_build_object('claimed_by', p_user_id));
        INSERT INTO discordsh.vanities (name, listing_id, paid_until)
        VALUES (v_name, p_listing_id, 'infinity');
        RETURN QUERY SELECT true, v_name, NULL::TIMESTAMPTZ,
            format('discord.sh/%s is yours for as long as it points at a live listing.', v_name);
        RETURN;
    END IF;

    -- A retried claim finds the name taken above, so a fresh key per call
    -- cannot charge twice.
    BEGIN
        PERFORM wallet.service_debit(v_account, 'credits', v_rent, 'purchase',
            'discord.sh/' || v_name || ': first month', 'discordsh_vanity:' || v_name,
            NULL, gen_random_uuid());
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('Not enough credits: discord.sh/%s costs %s credits a month.', v_name, v_rent);
        RETURN;
    END;

    PERFORM discordsh.vanity_mint(v_account, v_name, jsonb_build_object('claimed_by', p_user_id));
    v_until := NOW() + INTERVAL '30 days';
    INSERT INTO discordsh.vanities (name, listing_id, paid_until)
    VALUES (v_name, p_listing_id, v_until);

    RETURN QUERY SELECT true, v_name, v_until,
        format('discord.sh/%s is yours, paid until %s.', v_name,
               to_char(v_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY'));
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_vanity_attach(
    p_user_id    UUID,
    p_name       TEXT,
    p_listing_id TEXT
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name TEXT := lower(btrim(coalesce(p_name, '')));
    h      RECORD;
BEGIN
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO h FROM discordsh.vanity_holder(v_name);
    IF NOT FOUND OR h.user_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, 'That name is not yours.';
        RETURN;
    END IF;
    IF p_listing_id IS NOT NULL AND NOT discordsh.vanity_can_point(p_user_id, p_listing_id) THEN
        RETURN QUERY SELECT false, 'That listing is not yours.';
        RETURN;
    END IF;
    IF discordsh.vanity_rent(v_name) = 0 AND EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id AND l.kind = 'server' AND l.verified_at IS NULL
    ) THEN
        RETURN QUERY SELECT false, 'Verify that server before pointing a free name at it.';
        RETURN;
    END IF;
    UPDATE discordsh.vanities v SET listing_id = p_listing_id, updated_at = NOW()
     WHERE v.name = v_name;
    IF discordsh.vanity_rent(v_name) = 0 THEN
        PERFORM discordsh.vanity_settle_free(v_name);
    END IF;
    RETURN QUERY SELECT true,
        CASE WHEN p_listing_id IS NOT NULL THEN format('discord.sh/%s points at your listing.', v_name)
             WHEN discordsh.vanity_rent(v_name) = 0
                THEN format('discord.sh/%s points nowhere now; point it at a live listing within 37 days or it is released.', v_name)
             ELSE format('discord.sh/%s points nowhere now.', v_name) END;
END;
$$;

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

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.service_vanity_claim(UUID, TEXT, TEXT)',
        'discordsh.service_vanity_attach(UUID, TEXT, TEXT)',
        'discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)'
    ] LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', f);
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', f);
    END LOOP;
END;
$$;

NOTIFY pgrst, 'reload schema';

-- migrate:down

CREATE OR REPLACE FUNCTION discordsh.service_vanity_claim(
    p_user_id    UUID,
    p_name       TEXT,
    p_listing_id TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, name TEXT, paid_until TIMESTAMPTZ, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name    TEXT := lower(btrim(coalesce(p_name, '')));
    v_problem TEXT := discordsh.vanity_problem(v_name);
    v_rent    BIGINT;
    v_account UUID;
    v_until   TIMESTAMPTZ;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'Sign in to claim a name.';
        RETURN;
    END IF;
    IF v_problem IS NOT NULL THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, v_problem;
        RETURN;
    END IF;
    -- The holder's lock before the name's, everywhere both are taken.
    PERFORM pg_advisory_xact_lock(hashtextextended('discordsh_vanity_user:' || p_user_id::text, 0));
    PERFORM discordsh.vanity_lock(v_name);
    IF discordsh.vanity_taken(v_name) THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name is taken.';
        RETURN;
    END IF;
    IF (SELECT count(*) FROM inventory.item i
          JOIN wallet.account a ON a.id = i.owner_account
         WHERE i.kind = 'discordsh_vanity' AND i.state IN ('held', 'listing_escrow')
           AND a.kind = 'user' AND a.user_id = p_user_id) >= 10 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            'You hold 10 names, the most one account can claim.';
        RETURN;
    END IF;
    v_rent := discordsh.vanity_rent(v_name);
    IF v_rent = 0 AND p_listing_id IS NULL THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            'A free name has to point at one of your live listings.';
        RETURN;
    END IF;
    IF v_rent = 0 AND (SELECT count(*) FROM inventory.item i
          JOIN wallet.account a ON a.id = i.owner_account
         WHERE i.kind = 'discordsh_vanity' AND i.state IN ('held', 'listing_escrow')
           AND a.kind = 'user' AND a.user_id = p_user_id
           AND discordsh.vanity_rent(i.ref) = 0) >= discordsh.vanity_free_cap() THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('You hold %s free names, the most one account can claim.',
                   discordsh.vanity_free_cap());
        RETURN;
    END IF;
    IF p_listing_id IS NOT NULL AND NOT discordsh.vanity_can_point(p_user_id, p_listing_id) THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That listing is not yours.';
        RETURN;
    END IF;

    v_account := wallet.ensure_user_account(p_user_id);
    IF v_rent = 0 THEN
        PERFORM discordsh.vanity_mint(v_account, v_name, jsonb_build_object('claimed_by', p_user_id));
        INSERT INTO discordsh.vanities (name, listing_id, paid_until)
        VALUES (v_name, p_listing_id, 'infinity');
        RETURN QUERY SELECT true, v_name, NULL::TIMESTAMPTZ,
            format('discord.sh/%s is yours for as long as it points at a live listing.', v_name);
        RETURN;
    END IF;

    -- A retried claim finds the name taken above, so a fresh key per call
    -- cannot charge twice.
    BEGIN
        PERFORM wallet.service_debit(v_account, 'credits', v_rent, 'purchase',
            'discord.sh/' || v_name || ': first month', 'discordsh_vanity:' || v_name,
            NULL, gen_random_uuid());
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('Not enough credits: discord.sh/%s costs %s credits a month.', v_name, v_rent);
        RETURN;
    END;

    PERFORM discordsh.vanity_mint(v_account, v_name, jsonb_build_object('claimed_by', p_user_id));
    v_until := NOW() + INTERVAL '30 days';
    INSERT INTO discordsh.vanities (name, listing_id, paid_until)
    VALUES (v_name, p_listing_id, v_until);

    RETURN QUERY SELECT true, v_name, v_until,
        format('discord.sh/%s is yours, paid until %s.', v_name,
               to_char(v_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY'));
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_vanity_attach(
    p_user_id    UUID,
    p_name       TEXT,
    p_listing_id TEXT
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name TEXT := lower(btrim(coalesce(p_name, '')));
    h      RECORD;
BEGIN
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO h FROM discordsh.vanity_holder(v_name);
    IF NOT FOUND OR h.user_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, 'That name is not yours.';
        RETURN;
    END IF;
    IF p_listing_id IS NOT NULL AND NOT discordsh.vanity_can_point(p_user_id, p_listing_id) THEN
        RETURN QUERY SELECT false, 'That listing is not yours.';
        RETURN;
    END IF;
    UPDATE discordsh.vanities v SET listing_id = p_listing_id, updated_at = NOW()
     WHERE v.name = v_name;
    IF discordsh.vanity_rent(v_name) = 0 THEN
        PERFORM discordsh.vanity_settle_free(v_name);
    END IF;
    RETURN QUERY SELECT true,
        CASE WHEN p_listing_id IS NOT NULL THEN format('discord.sh/%s points at your listing.', v_name)
             WHEN discordsh.vanity_rent(v_name) = 0
                THEN format('discord.sh/%s points nowhere now; point it at a live listing within 37 days or it is released.', v_name)
             ELSE format('discord.sh/%s points nowhere now.', v_name) END;
END;
$$;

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

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.service_vanity_claim(UUID, TEXT, TEXT)',
        'discordsh.service_vanity_attach(UUID, TEXT, TEXT)',
        'discordsh.service_verify_server(TEXT, UUID, TEXT, BIGINT)'
    ] LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', f);
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', f);
    END LOOP;
END;
$$;

NOTIFY pgrst, 'reload schema';
