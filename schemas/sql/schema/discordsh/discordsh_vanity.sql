-- ============================================================
-- DISCORDSH — vanity names: discord.sh/<name>, free when long, rented when short.
--
-- A name is an inventory item (kind discordsh_vanity, ref = the name), so
-- it is owned by a wallet account and sold on the existing marketplace,
-- whose escrow moves it to the buyer. A sale consumes the seller's row and
-- mints the buyer's, so nothing here is keyed by item id: the name is the
-- key, and its holder is whoever holds a live item for it.
--
-- Rent is credits per 30 days, by length: 2 letters 1000, 3 letters 300, 4
-- and 5 letters 100. Paid time goes with the name to a buyer. Past paid_until
-- the name has 7 days of grace and still works; then 30 days held, off but
-- renewable by its holder; then service_vanity_sweep releases it.
--
-- A name of vanity_free_length or more has no rent and cannot be sold, or it
-- would be free stock for the market. It is claimed pointing at a live listing
-- of its holder, an account claims at most vanity_free_cap of them, and it
-- needs no renewal while it points at one. Its paid_until is 'infinity' until
-- it points at nothing; then it is the moment that was noticed, and the same
-- grace and hold run from it, so dead names return. vanity_until is the one
-- reading of the clock: a pointer that died before the sweep stamped it is
-- already counted, and one that came back is already forgiven.
--
-- A name never leaves the platform: a guard on inventory.item keeps its
-- item held, in escrow or consumed, and lets only discord.sh and a market
-- settle make one. A guard on wallet.listing lets a rented name be put up for
-- sale only while its rent is paid, and only until its grace would end, so no
-- sale can settle a name that no longer resolves.
--
-- The name points at one of its holder's live listings. A pointer to a
-- listing the holder does not own (after a sale) resolves to nothing.
--
-- Staff can reclaim a name (unused paid rent refunded, name reserved) and
-- can grant one, a reserved one included. Granted time is free_until and is
-- never refunded.
--
-- Mirror of dbmate/migrations/20261031150000_discordsh_vanity.sql and
-- 20261106120000_discordsh_vanity_free_names.sql. The unique index on
-- inventory.item lives in inventory/inventory_core.sql; the guard triggers on
-- inventory.item and wallet.listing are made here, after their functions.
-- ============================================================

CREATE TABLE discordsh.vanities (
    name        TEXT PRIMARY KEY
                CONSTRAINT vanities_name_valid
                CHECK (name ~ '^[a-z0-9](?:[a-z0-9-]{0,30}[a-z0-9])$' AND name !~ '--'),
    listing_id  TEXT REFERENCES discordsh.listings (listing_id) ON DELETE SET NULL,
    -- 'infinity' on a free name whose clock is not running: unlike NULL, every
    -- comparison with it still reads as active. Never sent to a client.
    paid_until  TIMESTAMPTZ NOT NULL,
    -- Up to here the time was granted, not paid: it is never refunded.
    free_until  TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ
);
COMMENT ON TABLE discordsh.vanities IS
    'A discord.sh/<name>, rented or free. Its holder is the account holding the live discordsh_vanity item with this ref.';

CREATE INDEX vanities_paid_until_idx ON discordsh.vanities (paid_until);
CREATE INDEX vanities_listing_id_fkey_idx ON discordsh.vanities (listing_id);

CREATE TABLE discordsh.vanity_reserved (
    name        TEXT PRIMARY KEY CHECK (name ~ '^[a-z0-9-]{2,32}$'),
    reason      TEXT NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 200),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
COMMENT ON TABLE discordsh.vanity_reserved IS
    'Names nobody can claim: the site''s own paths, and brands. Staff can still grant one.';

ALTER TABLE discordsh.vanities ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.vanity_reserved ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON discordsh.vanities, discordsh.vanity_reserved FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT, INSERT, UPDATE, DELETE ON discordsh.vanities, discordsh.vanity_reserved TO service_role;

INSERT INTO discordsh.vanity_reserved (name, reason)
SELECT n, 'site path' FROM unnest(ARRAY[
    '404', 'about', 'account', 'admin', 'api', 'app', 'assets', 'auth', 'blog', 'bot',
    'bots', 'cdn', 'chat', 'contact', 'cookies', 'dashboard', 'data', 'disclaimer',
    'discord', 'docs', 'eula', 'faq', 'guide', 'guides', 'health', 'healthz', 'help',
    'home', 'i18n', 'images', 'invite', 'join', 'legal', 'login', 'logout', 'market',
    'me', 'new', 'offline', 'premium', 'privacy', 'profile', 'search', 'server',
    'servers', 'settings', 'signin', 'signup', 'sitemap', 'staff', 'static', 'status',
    'store', 'support', 'tag', 'tags', 'terms', 'top', 'tos', 'user', 'users',
    'vanity', 'version', 'vote', 'wallet', 'www'
]) AS n
UNION ALL
SELECT n, 'brand or impersonation' FROM unnest(ARRAY[
    'discordsh', 'discord-sh', 'kbve', 'rareicon', 'moderator', 'mod', 'mods',
    'official', 'everyone', 'here', 'nitro', 'clyde', 'minecraft', 'mojang',
    'roblox', 'fortnite', 'epic', 'epicgames', 'valorant', 'riot', 'riotgames',
    'leagueoflegends', 'steam', 'valve', 'twitch', 'youtube', 'google',
    'microsoft', 'xbox', 'playstation', 'sony', 'nintendo', 'apple', 'meta',
    'facebook', 'instagram', 'tiktok', 'twitter', 'reddit', 'spotify', 'openai',
    'anthropic', 'github', 'genshin', 'hoyoverse', 'pokemon', 'blizzard',
    'overwatch', 'activision', 'callofduty', 'ea', 'ubisoft', 'rockstar', 'gta'
]) AS n
ON CONFLICT (name) DO NOTHING;

-- ===========================================
-- HELPERS
-- ===========================================

CREATE FUNCTION discordsh.vanity_free_length()
RETURNS INTEGER
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT 6
$$;
COMMENT ON FUNCTION discordsh.vanity_free_length() IS
    'The shortest name with no rent.';

CREATE FUNCTION discordsh.vanity_free_cap()
RETURNS INTEGER
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT 3
$$;
COMMENT ON FUNCTION discordsh.vanity_free_cap() IS
    'The most free names one account can claim.';

-- A month of a name at its length, free or not: paid time bought before a name
-- went free is refunded at this rate, not at its rent of nothing.
CREATE FUNCTION discordsh.vanity_rate(p_name TEXT)
RETURNS BIGINT
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT CASE char_length(p_name) WHEN 2 THEN 1000 WHEN 3 THEN 300 ELSE 100 END::BIGINT
$$;

CREATE FUNCTION discordsh.vanity_rent(p_name TEXT)
RETURNS BIGINT
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT CASE WHEN char_length(p_name) >= discordsh.vanity_free_length() THEN 0
                ELSE discordsh.vanity_rate(p_name) END::BIGINT
$$;
COMMENT ON FUNCTION discordsh.vanity_rent(TEXT) IS
    'Credits per 30 days for a name: shorter names are scarcer, long ones are free.';

-- active, grace (still works), held (off, renewable), lapsed (to release).
CREATE FUNCTION discordsh.vanity_state(p_paid_until TIMESTAMPTZ)
RETURNS TEXT
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT CASE
        WHEN NOW() < p_paid_until THEN 'active'
        WHEN NOW() < p_paid_until + INTERVAL '7 days' THEN 'grace'
        WHEN NOW() < p_paid_until + INTERVAL '37 days' THEN 'held'
        ELSE 'lapsed'
    END
$$;

CREATE FUNCTION discordsh.vanity_problem(p_name TEXT)
RETURNS TEXT
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT CASE
        WHEN p_name IS NULL OR p_name !~ '^[a-z0-9](?:[a-z0-9-]{0,30}[a-z0-9])$'
            THEN 'A name is 2 to 32 lowercase letters, digits and hyphens, and starts and ends with a letter or digit.'
        WHEN p_name ~ '--' THEN 'A name cannot have two hyphens in a row.'
        WHEN EXISTS (SELECT 1 FROM discordsh.vanity_reserved r WHERE r.name = p_name)
            THEN 'That name is reserved.'
    END
$$;

-- Every claim, renew, grant, reclaim and release of a name takes this first.
CREATE FUNCTION discordsh.vanity_lock(p_name TEXT)
RETURNS VOID
LANGUAGE sql
SET search_path = ''
AS $$
    SELECT pg_advisory_xact_lock(hashtextextended('discordsh_vanity:' || p_name, 0))
$$;

-- The sweep's way in: a name someone is working on is left for the next run,
-- rather than waited on while the sweep holds other locks.
CREATE FUNCTION discordsh.vanity_try_lock(p_name TEXT)
RETURNS BOOLEAN
LANGUAGE sql
SET search_path = ''
AS $$
    SELECT pg_try_advisory_xact_lock(hashtextextended('discordsh_vanity:' || p_name, 0))
$$;

-- Taken: a row, or any item for it that is not consumed, wherever it is.
CREATE FUNCTION discordsh.vanity_taken(p_name TEXT)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (SELECT 1 FROM discordsh.vanities v WHERE v.name = p_name)
        OR EXISTS (SELECT 1 FROM inventory.item i
                    WHERE i.kind = 'discordsh_vanity' AND i.ref = p_name
                      AND i.state <> 'consumed')
$$;

-- The live item for a name and who holds it.
CREATE FUNCTION discordsh.vanity_holder(p_name TEXT)
RETURNS TABLE(item_id UUID, state inventory.item_state, account_id UUID, user_id UUID)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT i.id, i.state, i.owner_account, a.user_id
      FROM inventory.item i
      JOIN wallet.account a ON a.id = i.owner_account
     WHERE i.kind = 'discordsh_vanity'
       AND i.ref = p_name
       AND i.state IN ('held', 'listing_escrow')
$$;

CREATE FUNCTION discordsh.vanity_can_point(p_user_id UUID, p_listing_id TEXT)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1 FROM discordsh.listings l
         WHERE l.listing_id = p_listing_id
           AND l.owner_id = p_user_id
           AND l.status IN (1, 2)
    )
$$;

CREATE FUNCTION discordsh.vanity_points(p_name TEXT, p_listing_id TEXT)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (SELECT 1 FROM discordsh.vanity_holder(p_name) h
                    WHERE discordsh.vanity_can_point(h.user_id, p_listing_id))
$$;

-- The clock every state is read from. Granted time on a free name stands
-- whether or not it points anywhere.
CREATE FUNCTION discordsh.vanity_until(
    p_name       TEXT,
    p_listing_id TEXT,
    p_paid_until TIMESTAMPTZ,
    p_free_until TIMESTAMPTZ
)
RETURNS TIMESTAMPTZ
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT CASE
        WHEN discordsh.vanity_rent(p_name) > 0 THEN p_paid_until
        WHEN p_free_until > NOW() THEN p_free_until
        WHEN discordsh.vanity_points(p_name, p_listing_id) THEN 'infinity'::TIMESTAMPTZ
        WHEN isfinite(p_paid_until) AND p_paid_until <= NOW() THEN p_paid_until
        ELSE NOW()
    END
$$;

-- Paid time not yet used, in credits. Granted time was never paid for.
CREATE FUNCTION discordsh.vanity_unused_rent(
    p_name       TEXT,
    p_paid_until TIMESTAMPTZ,
    p_free_until TIMESTAMPTZ
)
RETURNS BIGINT
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT CASE
        WHEN isfinite(p_paid_until)
             AND p_paid_until > GREATEST(NOW(), coalesce(p_free_until, NOW()))
        THEN floor(discordsh.vanity_rate(p_name)
                   * extract(epoch FROM p_paid_until - GREATEST(NOW(), coalesce(p_free_until, NOW())))
                   / extract(epoch FROM INTERVAL '30 days'))::BIGINT
        ELSE 0
    END
$$;

-- Takes a name's item off the market. False when it cannot be yet: its sale
-- has run out but the market's expiry job has not closed it, and cancel
-- refuses an expired listing.
CREATE FUNCTION discordsh.vanity_unlist(p_name TEXT, p_reason TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    h  RECORD;
    wl RECORD;
BEGIN
    SELECT * INTO h FROM discordsh.vanity_holder(p_name);
    IF NOT FOUND OR h.state = 'held' THEN
        RETURN true;
    END IF;
    SELECT l.id, l.expires_at INTO wl
      FROM wallet.listing l
     WHERE l.item_id = h.item_id AND l.status = 'active'
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE WARNING 'discord.sh/% is in escrow with no active market listing', p_name;
        RETURN false;
    END IF;
    IF wl.expires_at <= NOW() THEN
        RETURN false;
    END IF;
    PERFORM wallet.service_cancel_listing(wl.id, h.account_id, p_reason);
    RETURN true;
END;
$$;

-- Ends a name's item: off the market, then consumed. False when it is in a
-- sale that cannot be stopped yet, or one that began since it was unlisted.
-- The item row is locked here, so a listing being made for it waits, and
-- then finds it consumed.
CREATE FUNCTION discordsh.vanity_burn(p_name TEXT, p_reason TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_item  UUID;
    v_state inventory.item_state;
BEGIN
    IF NOT discordsh.vanity_unlist(p_name, p_reason) THEN
        RETURN false;
    END IF;
    SELECT i.id, i.state INTO v_item, v_state
      FROM inventory.item i
     WHERE i.kind = 'discordsh_vanity' AND i.ref = p_name
       AND i.state IN ('held', 'listing_escrow')
     FOR UPDATE;
    IF NOT FOUND THEN
        RETURN true;
    END IF;
    IF v_state <> 'held' THEN
        RETURN false;
    END IF;
    UPDATE inventory.item SET state = 'consumed', updated_at = NOW()
     WHERE id = v_item AND state = 'held';
    IF NOT FOUND THEN
        RETURN false;
    END IF;
    INSERT INTO inventory.transition (item_id, from_state, to_state, actor, reason, metadata)
    VALUES (v_item, 'held', 'consumed', 'discordsh', p_reason,
            jsonb_build_object('name', p_name));
    RETURN true;
END;
$$;

-- Brings a free name to its rules: off the market, its unused paid time
-- refunded to whoever holds it now, its clock stamped. A buyer of a sale that
-- could not be stopped gets the refund, having paid for that time. False when
-- it is in such a sale; the sweep comes back to it. Take the name's lock first.
CREATE FUNCTION discordsh.vanity_settle_free(p_name TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_row    discordsh.vanities%ROWTYPE;
    v_refund BIGINT;
    h        RECORD;
BEGIN
    IF NOT discordsh.vanity_unlist(p_name, 'discord.sh name went free') THEN
        RETURN false;
    END IF;
    SELECT * INTO v_row FROM discordsh.vanities v WHERE v.name = p_name;
    IF NOT FOUND THEN
        RETURN true;
    END IF;
    SELECT h0.* INTO h FROM discordsh.vanity_holder(p_name) h0;
    IF h.item_id IS NOT NULL THEN
        PERFORM 1 FROM inventory.item i WHERE i.id = h.item_id AND i.state = 'held' FOR UPDATE;
        IF NOT FOUND THEN
            RETURN false;
        END IF;
        v_refund := discordsh.vanity_unused_rent(p_name, v_row.paid_until, v_row.free_until);
        IF v_refund > 0 THEN
            PERFORM wallet.service_credit(h.account_id, 'credits', v_refund, 'refund',
                'discord.sh/' || p_name || ': unused rent, the name is free now',
                'discordsh_vanity:' || p_name, NULL, gen_random_uuid());
        END IF;
    END IF;
    UPDATE discordsh.vanities v
       SET paid_until = discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until),
           updated_at = NOW()
     WHERE v.name = p_name;
    RETURN true;
END;
$$;

-- A name minted to an account, and the transition that says where it came from.
CREATE FUNCTION discordsh.vanity_mint(p_account UUID, p_name TEXT, p_source JSONB)
RETURNS UUID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_item UUID;
BEGIN
    INSERT INTO inventory.item (owner_account, kind, ref, qty, nbt, state, source, source_ref)
    VALUES (p_account, 'discordsh_vanity', p_name, 1,
            jsonb_build_object('name', p_name), 'held', 'discordsh', p_source)
    RETURNING id INTO v_item;
    INSERT INTO inventory.transition (item_id, from_state, to_state, actor, reason, metadata)
    VALUES (v_item, 'transit_in', 'held', 'discordsh', 'vanity_claim',
            jsonb_build_object('name', p_name));
    RETURN v_item;
END;
$$;

-- ===========================================
-- GUARDS
-- ===========================================

-- A name is made only by discord.sh or by a market settle, and its item is
-- only ever held, in escrow or consumed: withdrawing it to a game would let
-- it be released here while it still exists there.
CREATE FUNCTION discordsh.trg_vanity_item_guard()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.kind = 'discordsh_vanity' AND NEW.kind <> OLD.kind THEN
        RAISE EXCEPTION 'a discord.sh name cannot become another item' USING ERRCODE = '42501';
    END IF;
    IF NEW.kind <> 'discordsh_vanity' THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'UPDATE' AND OLD.kind <> 'discordsh_vanity' THEN
        RAISE EXCEPTION 'an item cannot become a discord.sh name' USING ERRCODE = '42501';
    END IF;
    IF TG_OP = 'INSERT' AND NEW.source NOT IN ('discordsh', 'market_settle') THEN
        RAISE EXCEPTION 'a discord.sh name is only made by discord.sh' USING ERRCODE = '42501';
    END IF;
    IF NEW.state NOT IN ('held', 'listing_escrow', 'consumed') THEN
        RAISE EXCEPTION 'a discord.sh name cannot leave discord.sh' USING ERRCODE = '42501';
    END IF;
    IF TG_OP = 'UPDATE' AND OLD.state = 'consumed' AND NEW.state <> 'consumed' THEN
        RAISE EXCEPTION 'a consumed discord.sh name stays consumed' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER discordsh_vanity_item_guard
    BEFORE INSERT OR UPDATE ON inventory.item
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_vanity_item_guard();

-- A free name never goes on sale. A rented one goes on sale only with its rent
-- paid, and its sale must end by the end of its grace: the market can then never
-- settle a name that no longer resolves, and the sweep never has to stop a sale
-- that has bids.
CREATE FUNCTION discordsh.trg_vanity_listing_guard()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_name  TEXT;
    v_until TIMESTAMPTZ;
BEGIN
    IF NEW.item_id IS NULL THEN
        RETURN NEW;
    END IF;
    SELECT i.ref INTO v_name FROM inventory.item i
     WHERE i.id = NEW.item_id AND i.kind = 'discordsh_vanity';
    IF v_name IS NULL THEN
        RETURN NEW;
    END IF;
    IF discordsh.vanity_rent(v_name) = 0 THEN
        RAISE EXCEPTION 'discord.sh/% is a free name, so it cannot be sold', v_name
            USING ERRCODE = 'P0001';
    END IF;
    SELECT v.paid_until INTO v_until FROM discordsh.vanities v WHERE v.name = v_name;
    IF v_until IS NULL OR v_until <= NOW() THEN
        RAISE EXCEPTION 'discord.sh/% has rent due: renew it before selling it', v_name
            USING ERRCODE = 'P0001';
    END IF;
    IF NEW.expires_at > v_until + INTERVAL '7 days' THEN
        RAISE EXCEPTION 'a sale of discord.sh/% must end by %, when its paid time and grace run out',
            v_name, to_char((v_until + INTERVAL '7 days') AT TIME ZONE 'UTC', 'FMDD Mon YYYY HH24:MI "UTC"')
            USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER discordsh_vanity_listing_guard
    BEFORE INSERT ON wallet.listing
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_vanity_listing_guard();

-- ===========================================
-- OWNERS
-- ===========================================

CREATE FUNCTION discordsh.service_vanity_check(p_name TEXT)
RETURNS TABLE(name TEXT, available BOOLEAN, rent BIGINT, message TEXT)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name TEXT := lower(btrim(coalesce(p_name, '')));
    v_problem TEXT := discordsh.vanity_problem(v_name);
BEGIN
    IF v_problem IS NOT NULL THEN
        RETURN QUERY SELECT v_name, false, NULL::BIGINT, v_problem;
    ELSIF discordsh.vanity_taken(v_name) THEN
        RETURN QUERY SELECT v_name, false, discordsh.vanity_rent(v_name), 'That name is taken.';
    ELSE
        RETURN QUERY SELECT v_name, true, discordsh.vanity_rent(v_name),
            CASE WHEN discordsh.vanity_rent(v_name) = 0
                 THEN format('discord.sh/%s is available at no cost while it points at a live listing.', v_name)
                 ELSE format('discord.sh/%s is available for %s credits a month.', v_name, discordsh.vanity_rent(v_name))
            END;
    END IF;
END;
$$;

CREATE FUNCTION discordsh.service_vanity_claim(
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

CREATE FUNCTION discordsh.service_vanity_renew(
    p_user_id           UUID,
    p_name              TEXT,
    p_months            INTEGER DEFAULT 1,
    p_idempotency_key   UUID DEFAULT NULL,
    p_expected_total    BIGINT DEFAULT NULL,
    p_expected_currency TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, name TEXT, paid_until TIMESTAMPTZ, message TEXT,
              price_changed JSONB)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name  TEXT := lower(btrim(coalesce(p_name, '')));
    v_key   UUID := coalesce(p_idempotency_key, gen_random_uuid());
    v_rent  BIGINT := discordsh.vanity_rent(v_name);
    v_cost  BIGINT := v_rent * p_months;
    v_what  TEXT := format('discord.sh/%s: %s month(s)', v_name, p_months);
    v_until TIMESTAMPTZ;
    v_row   discordsh.vanities%ROWTYPE;
    h       RECORD;
BEGIN
    IF p_months IS NULL OR p_months NOT BETWEEN 1 AND 12 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'Renew for 1 to 12 months.', NULL::JSONB;
        RETURN;
    END IF;
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO v_row FROM discordsh.vanities v WHERE v.name = v_name;
    SELECT * INTO h FROM discordsh.vanity_holder(v_name);
    IF v_row.name IS NULL OR h.user_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name is not yours.', NULL::JSONB;
        RETURN;
    END IF;
    -- A retry of a renewal that went through answers as it did, unpaid twice.
    -- The key only counts for this holder's own renewal of this name; any
    -- other use of it is refused rather than answered as done.
    IF EXISTS (SELECT 1 FROM wallet.ledger l WHERE l.idempotency_key = v_key) THEN
        IF EXISTS (SELECT 1 FROM wallet.ledger l
                    WHERE l.idempotency_key = v_key
                      AND l.account_id = h.account_id
                      AND l.ref_type = 'discordsh_vanity:' || v_name
                      AND l.delta < 0
                      AND l.reason = v_what) THEN
            RETURN QUERY SELECT true, v_name, v_row.paid_until,
                format('discord.sh/%s is paid until %s.', v_name,
                       to_char(v_row.paid_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY')), NULL::JSONB;
        ELSE
            RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
                'That request was already used for something else; try again.', NULL::JSONB;
        END IF;
        RETURN;
    END IF;
    IF v_rent = 0 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('discord.sh/%s has no rent to renew: it stays yours while it points at a live listing.', v_name), NULL::JSONB;
        RETURN;
    END IF;
    IF discordsh.vanity_state(v_row.paid_until) = 'lapsed' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name has been released.', NULL::JSONB;
        RETURN;
    END IF;

    IF p_expected_total IS DISTINCT FROM v_cost OR p_expected_currency IS DISTINCT FROM 'credits' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('This is not the price you were shown, so nothing was charged: %s month(s) of discord.sh/%s costs %s credits. Reload the page to see the price now.',
                   p_months, v_name, v_cost),
            jsonb_build_object('rent', v_rent, 'total', v_cost, 'currency', 'credits');
        RETURN;
    END IF;

    BEGIN
        PERFORM wallet.service_debit(h.account_id, 'credits', v_cost, 'purchase',
            v_what,
            'discordsh_vanity:' || v_name, NULL, v_key);
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('Not enough credits: %s month(s) of discord.sh/%s costs %s credits.',
                   p_months, v_name, v_cost), NULL::JSONB;
        RETURN;
    END;

    -- A lapse is not paid for: renewing after it starts from now.
    UPDATE discordsh.vanities v
       SET paid_until = GREATEST(v.paid_until, NOW()) + p_months * INTERVAL '30 days',
           updated_at = NOW()
     WHERE v.name = v_name
    RETURNING v.paid_until INTO v_until;

    RETURN QUERY SELECT true, v_name, v_until,
        format('discord.sh/%s is paid until %s.', v_name,
               to_char(v_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY')), NULL::JSONB;
END;
$$;

CREATE FUNCTION discordsh.service_vanity_attach(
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

CREATE FUNCTION discordsh.service_vanity_mine(p_user_id UUID)
RETURNS TABLE(
    name         TEXT,
    listing_id   TEXT,
    listing_name TEXT,
    paid_until   TIMESTAMPTZ,
    state        TEXT,
    rent         BIGINT,
    for_sale     BOOLEAN,
    item_id      UUID
)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT v.name,
           -- After a sale the pointer is the seller's; it is not shown as the buyer's.
           CASE WHEN l.owner_id = a.user_id THEN v.listing_id END,
           CASE WHEN l.owner_id = a.user_id THEN l.name END,
           CASE WHEN isfinite(u.until) THEN u.until END,
           discordsh.vanity_state(u.until),
           discordsh.vanity_rent(v.name),
           i.state = 'listing_escrow',
           i.id
      FROM inventory.item i
      JOIN wallet.account a ON a.id = i.owner_account
      JOIN discordsh.vanities v ON v.name = i.ref
      LEFT JOIN discordsh.listings l ON l.listing_id = v.listing_id
     CROSS JOIN LATERAL (SELECT discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until) AS until) u
     WHERE i.kind = 'discordsh_vanity'
       AND i.state IN ('held', 'listing_escrow')
       AND a.kind = 'user'
       AND a.user_id = p_user_id
     ORDER BY v.name
$$;

-- What discord.sh/<name> shows: a live listing of the name's holder, while
-- the name is free, or its rent is paid or in grace.
CREATE FUNCTION discordsh.service_vanity_resolve(p_name TEXT)
RETURNS TABLE(listing_id TEXT, kind TEXT, slug TEXT, invite_code TEXT)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT l.listing_id, l.kind, l.slug, s.invite_code
      FROM discordsh.vanities v
      JOIN inventory.item i
        ON i.kind = 'discordsh_vanity' AND i.ref = v.name
       AND i.state IN ('held', 'listing_escrow')
      JOIN wallet.account a ON a.id = i.owner_account
      JOIN discordsh.listings l
        ON l.listing_id = v.listing_id AND l.owner_id = a.user_id AND l.status = 1
      LEFT JOIN discordsh.servers s ON s.server_id = l.listing_id
     WHERE v.name = lower(btrim(p_name))
       AND NOW() < discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until) + INTERVAL '7 days'
$$;

-- ===========================================
-- SWEEP (kbve-ballot, on a timer)
-- ===========================================

-- Settles free names, takes names off the market when their grace ends,
-- releases names past their hold or with no live item, and consumes live items
-- with no name.
-- Each name is its own savepoint and is re-read under its lock, so one that
-- cannot be settled this run, or that was renewed meanwhile, is left alone.
CREATE FUNCTION discordsh.service_vanity_sweep(p_limit INTEGER DEFAULT 200)
RETURNS TABLE(unlisted INTEGER, released INTEGER, skipped INTEGER, settled INTEGER)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    r          RECORD;
    v_until    TIMESTAMPTZ;
    v_unlisted INTEGER := 0;
    v_released INTEGER := 0;
    v_skipped  INTEGER := 0;
    v_settled  INTEGER := 0;
    v_limit    INTEGER := LEAST(GREATEST(coalesce(p_limit, 200), 1), 1000);
BEGIN
    FOR r IN
        SELECT v.name FROM discordsh.vanities v
         WHERE discordsh.vanity_rent(v.name) = 0
           AND (v.paid_until <> discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until)
                OR EXISTS (SELECT 1 FROM discordsh.vanity_holder(v.name) h
                            WHERE h.state = 'listing_escrow'))
         LIMIT v_limit
    LOOP
        BEGIN
            IF NOT discordsh.vanity_try_lock(r.name) THEN
                v_skipped := v_skipped + 1;
                CONTINUE;
            END IF;
            IF discordsh.vanity_settle_free(r.name) THEN
                v_settled := v_settled + 1;
            ELSE
                v_skipped := v_skipped + 1;
            END IF;
        EXCEPTION WHEN OTHERS THEN
            v_skipped := v_skipped + 1;
            RAISE WARNING 'vanity sweep: settling % failed: %', r.name, SQLERRM;
        END;
    END LOOP;

    FOR r IN
        SELECT v.name FROM discordsh.vanities v
         WHERE NOW() >= discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until) + INTERVAL '7 days'
           AND EXISTS (SELECT 1 FROM discordsh.vanity_holder(v.name) h
                        WHERE h.state = 'listing_escrow')
         ORDER BY v.paid_until
         LIMIT v_limit
    LOOP
        BEGIN
            IF NOT discordsh.vanity_try_lock(r.name) THEN
                v_skipped := v_skipped + 1;
                CONTINUE;
            END IF;
            SELECT discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until) INTO v_until
              FROM discordsh.vanities v WHERE v.name = r.name;
            CONTINUE WHEN v_until IS NULL OR NOW() < v_until + INTERVAL '7 days';
            IF discordsh.vanity_unlist(r.name, 'discord.sh vanity rent unpaid') THEN
                v_unlisted := v_unlisted + 1;
            ELSE
                v_skipped := v_skipped + 1;
            END IF;
        EXCEPTION WHEN OTHERS THEN
            v_skipped := v_skipped + 1;
            RAISE WARNING 'vanity sweep: unlisting % failed: %', r.name, SQLERRM;
        END;
    END LOOP;

    FOR r IN
        SELECT v.name FROM discordsh.vanities v
         WHERE NOW() >= discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until) + INTERVAL '37 days'
            OR NOT EXISTS (SELECT 1 FROM discordsh.vanity_holder(v.name))
         ORDER BY v.paid_until
         LIMIT v_limit
    LOOP
        BEGIN
            IF NOT discordsh.vanity_try_lock(r.name) THEN
                v_skipped := v_skipped + 1;
                CONTINUE;
            END IF;
            SELECT discordsh.vanity_until(v.name, v.listing_id, v.paid_until, v.free_until) INTO v_until
              FROM discordsh.vanities v WHERE v.name = r.name;
            CONTINUE WHEN v_until IS NULL;
            CONTINUE WHEN NOW() < v_until + INTERVAL '37 days'
                AND EXISTS (SELECT 1 FROM discordsh.vanity_holder(r.name));
            -- An item somewhere other than here keeps its name taken.
            IF EXISTS (SELECT 1 FROM inventory.item i
                        WHERE i.kind = 'discordsh_vanity' AND i.ref = r.name
                          AND i.state NOT IN ('held', 'listing_escrow', 'consumed')) THEN
                v_skipped := v_skipped + 1;
                CONTINUE;
            END IF;
            IF NOT discordsh.vanity_burn(r.name, 'vanity_released') THEN
                v_skipped := v_skipped + 1;
                CONTINUE;
            END IF;
            DELETE FROM discordsh.vanities v WHERE v.name = r.name;
            v_released := v_released + 1;
        EXCEPTION WHEN OTHERS THEN
            v_skipped := v_skipped + 1;
            RAISE WARNING 'vanity sweep: releasing % failed: %', r.name, SQLERRM;
        END;
    END LOOP;

    FOR r IN
        SELECT i.ref AS name FROM inventory.item i
         WHERE i.kind = 'discordsh_vanity' AND i.state IN ('held', 'listing_escrow')
           AND NOT EXISTS (SELECT 1 FROM discordsh.vanities v WHERE v.name = i.ref)
         LIMIT v_limit
    LOOP
        BEGIN
            IF NOT discordsh.vanity_try_lock(r.name) THEN
                v_skipped := v_skipped + 1;
                CONTINUE;
            END IF;
            CONTINUE WHEN EXISTS (SELECT 1 FROM discordsh.vanities v WHERE v.name = r.name);
            IF discordsh.vanity_burn(r.name, 'vanity_orphan') THEN
                v_released := v_released + 1;
            ELSE
                v_skipped := v_skipped + 1;
            END IF;
        EXCEPTION WHEN OTHERS THEN
            v_skipped := v_skipped + 1;
            RAISE WARNING 'vanity sweep: orphan % failed: %', r.name, SQLERRM;
        END;
    END LOOP;

    RETURN QUERY SELECT v_unlisted, v_released, v_skipped, v_settled;
END;
$$;

-- ===========================================
-- STAFF
-- ===========================================

-- Takes a name back, refunds the paid rent not yet used, and reserves it
-- unless told not to. It comes off the market first, so the refund goes to
-- whoever holds it once no sale can move it.
CREATE FUNCTION discordsh.service_staff_vanity_reclaim(
    p_staff_id UUID,
    p_name     TEXT,
    p_reason   TEXT,
    p_reserve  BOOLEAN DEFAULT true
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name   TEXT := lower(btrim(coalesce(p_name, '')));
    v_row    discordsh.vanities%ROWTYPE;
    v_refund BIGINT := 0;
    h        RECORD;
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 'Staff only.';
        RETURN;
    END IF;
    IF p_reason IS NULL OR char_length(btrim(p_reason)) NOT BETWEEN 3 AND 200 THEN
        RETURN QUERY SELECT false, 'Give a reason of 3 to 200 characters.';
        RETURN;
    END IF;
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO v_row FROM discordsh.vanities v WHERE v.name = v_name;
    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 'Nobody holds that name.';
        RETURN;
    END IF;
    IF NOT discordsh.vanity_unlist(v_name, 'discord.sh vanity reclaimed by staff') THEN
        RETURN QUERY SELECT false,
            'That name is in a market sale that is closing; try again in a few minutes.';
        RETURN;
    END IF;

    -- Locked and held, or a listing began since it was unlisted: then wait.
    SELECT h0.* INTO h FROM discordsh.vanity_holder(v_name) h0;
    IF h.item_id IS NOT NULL THEN
        PERFORM 1 FROM inventory.item i WHERE i.id = h.item_id AND i.state = 'held' FOR UPDATE;
        IF NOT FOUND THEN
            RETURN QUERY SELECT false,
                'That name was just put up for sale; try again to take it off the market.';
            RETURN;
        END IF;
    END IF;
    IF h.account_id IS NOT NULL THEN
        v_refund := discordsh.vanity_unused_rent(v_name, v_row.paid_until, v_row.free_until);
        IF v_refund > 0 THEN
            PERFORM wallet.service_credit(h.account_id, 'credits', v_refund, 'refund',
                'discord.sh/' || v_name || ': unused rent, reclaimed by staff',
                'discordsh_vanity:' || v_name, NULL, gen_random_uuid());
        END IF;
    END IF;

    PERFORM discordsh.vanity_burn(v_name, 'vanity_reclaimed');
    DELETE FROM discordsh.vanities v WHERE v.name = v_name;
    IF coalesce(p_reserve, true) THEN
        INSERT INTO discordsh.vanity_reserved (name, reason)
        VALUES (v_name, left(btrim(p_reason), 200))
        ON CONFLICT (name) DO NOTHING;
    END IF;
    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (v_row.listing_id, p_staff_id, 'vanity',
            jsonb_build_object('name', v_name, 'op', 'reclaim', 'reason', btrim(p_reason),
                               'refund', v_refund, 'holder', h.user_id));

    RETURN QUERY SELECT true, format('discord.sh/%s reclaimed; %s credits refunded.', v_name, v_refund);
END;
$$;

-- Gives a name, reserved or not, to someone for free for some months.
CREATE FUNCTION discordsh.service_staff_vanity_grant(
    p_staff_id   UUID,
    p_name       TEXT,
    p_user_id    UUID,
    p_months     INTEGER,
    p_listing_id TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name    TEXT := lower(btrim(coalesce(p_name, '')));
    v_until   TIMESTAMPTZ;
    v_account UUID;
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 'Staff only.';
        RETURN;
    END IF;
    IF v_name !~ '^[a-z0-9](?:[a-z0-9-]{0,30}[a-z0-9])$' OR v_name ~ '--' THEN
        RETURN QUERY SELECT false, 'Not a valid name.';
        RETURN;
    END IF;
    IF p_months IS NULL OR p_months NOT BETWEEN 1 AND 120 THEN
        RETURN QUERY SELECT false, 'Grant 1 to 120 months.';
        RETURN;
    END IF;
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, 'No such user.';
        RETURN;
    END IF;
    IF p_listing_id IS NOT NULL AND NOT discordsh.vanity_can_point(p_user_id, p_listing_id) THEN
        RETURN QUERY SELECT false, 'That listing is not theirs.';
        RETURN;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('discordsh_vanity_user:' || p_user_id::text, 0));
    PERFORM discordsh.vanity_lock(v_name);
    IF discordsh.vanity_taken(v_name) THEN
        RETURN QUERY SELECT false, 'That name is taken; reclaim it first.';
        RETURN;
    END IF;

    -- auth.users is not service_role's to read; the account's key to it is
    -- what says the user exists.
    BEGIN
        v_account := wallet.ensure_user_account(p_user_id);
    EXCEPTION WHEN foreign_key_violation THEN
        RETURN QUERY SELECT false, 'No such user.';
        RETURN;
    END;
    PERFORM discordsh.vanity_mint(v_account, v_name,
                                  jsonb_build_object('granted_by', p_staff_id));
    v_until := NOW() + p_months * INTERVAL '30 days';
    INSERT INTO discordsh.vanities (name, listing_id, paid_until, free_until)
    VALUES (v_name, p_listing_id, v_until, v_until);
    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (p_listing_id, p_staff_id, 'vanity',
            jsonb_build_object('name', v_name, 'op', 'grant', 'to', p_user_id, 'months', p_months));

    RETURN QUERY SELECT true, format('discord.sh/%s granted until %s.', v_name,
                                     to_char(v_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY'));
END;
$$;

-- ===========================================
-- PRIVILEGES
-- ===========================================

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.vanity_free_length()',
        'discordsh.vanity_free_cap()',
        'discordsh.vanity_rate(TEXT)',
        'discordsh.vanity_rent(TEXT)',
        'discordsh.vanity_state(TIMESTAMPTZ)',
        'discordsh.vanity_problem(TEXT)',
        'discordsh.vanity_lock(TEXT)',
        'discordsh.vanity_try_lock(TEXT)',
        'discordsh.vanity_taken(TEXT)',
        'discordsh.vanity_holder(TEXT)',
        'discordsh.vanity_can_point(UUID, TEXT)',
        'discordsh.vanity_points(TEXT, TEXT)',
        'discordsh.vanity_until(TEXT, TEXT, TIMESTAMPTZ, TIMESTAMPTZ)',
        'discordsh.vanity_unused_rent(TEXT, TIMESTAMPTZ, TIMESTAMPTZ)',
        'discordsh.vanity_unlist(TEXT, TEXT)',
        'discordsh.vanity_burn(TEXT, TEXT)',
        'discordsh.vanity_settle_free(TEXT)',
        'discordsh.vanity_mint(UUID, TEXT, JSONB)',
        'discordsh.trg_vanity_item_guard()',
        'discordsh.trg_vanity_listing_guard()',
        'discordsh.service_vanity_check(TEXT)',
        'discordsh.service_vanity_claim(UUID, TEXT, TEXT)',
        'discordsh.service_vanity_renew(UUID, TEXT, INTEGER, UUID, BIGINT, TEXT)',
        'discordsh.service_vanity_attach(UUID, TEXT, TEXT)',
        'discordsh.service_vanity_mine(UUID)',
        'discordsh.service_vanity_resolve(TEXT)',
        'discordsh.service_vanity_sweep(INTEGER)',
        'discordsh.service_staff_vanity_reclaim(UUID, TEXT, TEXT, BOOLEAN)',
        'discordsh.service_staff_vanity_grant(UUID, TEXT, UUID, INTEGER, TEXT)'
    ] LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', f);
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', f);
    END LOOP;
END;
$$;
