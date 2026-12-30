-- migrate:up

-- ============================================================
-- DISCORDSH — vanity names of 6 or more characters go free.
--
-- Credits move to advertisement slots, so a long name stops being something
-- to charge for. Short names keep their rent and their trade. A free name
-- cannot be sold, must point at a live listing of its holder to be claimed,
-- is capped per account, and returns once it points at nothing. Who already
-- holds such a name keeps it, however many they hold.
--
-- Open market sales of these names are cancelled rather than left to settle,
-- bids refunded: a buyer would pay KHash for what is now free, and the paid
-- time they meant to buy is being refunded. A sale past its end that the
-- market has not closed cannot be cancelled; the sweep settles that name when
-- it has closed, and if it sold the refund goes to the buyer, who paid for
-- that time. A refund that fails here is left to the sweep the same way.
--
-- A name that had already fallen behind on rent starts its clock again here,
-- so nobody loses a name within 37 days of the rules changing.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_vanity.sql
-- Depends on: 20261031150000
-- ============================================================

COMMENT ON TABLE discordsh.vanities IS
    'A discord.sh/<name>, rented or free. Its holder is the account holding the live discordsh_vanity item with this ref.';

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

CREATE OR REPLACE FUNCTION discordsh.vanity_rent(p_name TEXT)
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

-- A free name never goes on sale. A rented one goes on sale only with its rent
-- paid, and its sale must end by the end of its grace: the market can then never
-- settle a name that no longer resolves, and the sweep never has to stop a sale
-- that has bids.
CREATE OR REPLACE FUNCTION discordsh.trg_vanity_listing_guard()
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

CREATE OR REPLACE FUNCTION discordsh.service_vanity_check(p_name TEXT)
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

CREATE OR REPLACE FUNCTION discordsh.service_vanity_renew(
    p_user_id         UUID,
    p_name            TEXT,
    p_months          INTEGER DEFAULT 1,
    p_idempotency_key UUID DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, name TEXT, paid_until TIMESTAMPTZ, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name  TEXT := lower(btrim(coalesce(p_name, '')));
    v_key   UUID := coalesce(p_idempotency_key, gen_random_uuid());
    v_cost  BIGINT;
    v_until TIMESTAMPTZ;
    v_row   discordsh.vanities%ROWTYPE;
    h       RECORD;
BEGIN
    IF p_months IS NULL OR p_months NOT BETWEEN 1 AND 12 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'Renew for 1 to 12 months.';
        RETURN;
    END IF;
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO v_row FROM discordsh.vanities v WHERE v.name = v_name;
    SELECT * INTO h FROM discordsh.vanity_holder(v_name);
    IF v_row.name IS NULL OR h.user_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name is not yours.';
        RETURN;
    END IF;
    IF discordsh.vanity_rent(v_name) = 0 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('discord.sh/%s has no rent to renew: it stays yours while it points at a live listing.', v_name);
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
                      AND l.delta = -(discordsh.vanity_rent(v_name) * p_months)) THEN
            RETURN QUERY SELECT true, v_name, v_row.paid_until,
                format('discord.sh/%s is paid until %s.', v_name,
                       to_char(v_row.paid_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY'));
        ELSE
            RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
                'That request was already used for something else; try again.';
        END IF;
        RETURN;
    END IF;
    IF discordsh.vanity_state(v_row.paid_until) = 'lapsed' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name has been released.';
        RETURN;
    END IF;

    v_cost := discordsh.vanity_rent(v_name) * p_months;
    BEGIN
        PERFORM wallet.service_debit(h.account_id, 'credits', v_cost, 'purchase',
            format('discord.sh/%s: %s month(s)', v_name, p_months),
            'discordsh_vanity:' || v_name, NULL, v_key);
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('Not enough credits: %s month(s) of discord.sh/%s costs %s credits.',
                   p_months, v_name, v_cost);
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

CREATE OR REPLACE FUNCTION discordsh.service_vanity_mine(p_user_id UUID)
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
CREATE OR REPLACE FUNCTION discordsh.service_vanity_resolve(p_name TEXT)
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

-- Takes a name back, refunds the paid rent not yet used, and reserves it
-- unless told not to. It comes off the market first, so the refund goes to
-- whoever holds it once no sale can move it.
CREATE OR REPLACE FUNCTION discordsh.service_staff_vanity_reclaim(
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

-- Its row type changes, which CREATE OR REPLACE cannot do.
DROP FUNCTION discordsh.service_vanity_sweep(INTEGER);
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

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.vanity_free_length()',
        'discordsh.vanity_free_cap()',
        'discordsh.vanity_rate(TEXT)',
        'discordsh.vanity_points(TEXT, TEXT)',
        'discordsh.vanity_until(TEXT, TEXT, TIMESTAMPTZ, TIMESTAMPTZ)',
        'discordsh.vanity_unused_rent(TEXT, TIMESTAMPTZ, TIMESTAMPTZ)',
        'discordsh.vanity_settle_free(TEXT)',
        'discordsh.service_vanity_sweep(INTEGER)'
    ] LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', f);
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', f);
    END LOOP;
END;
$$;

DO $$
DECLARE
    r RECORD;
BEGIN
    FOR r IN
        SELECT v.name FROM discordsh.vanities v
         WHERE discordsh.vanity_rent(v.name) = 0
         ORDER BY v.name
    LOOP
        BEGIN
            PERFORM discordsh.vanity_lock(r.name);
            IF NOT discordsh.vanity_settle_free(r.name) THEN
                RAISE WARNING 'discord.sh/% left for the sweep: its sale cannot be stopped yet', r.name;
            END IF;
        EXCEPTION WHEN OTHERS THEN
            RAISE WARNING 'discord.sh/% left for the sweep: %', r.name, SQLERRM;
        END;
    END LOOP;
END;
$$;

UPDATE discordsh.vanities v
   SET paid_until = NOW(), updated_at = NOW()
 WHERE discordsh.vanity_rent(v.name) = 0
   AND isfinite(v.paid_until)
   AND v.paid_until < NOW();

-- migrate:down

-- A name with no clock gets a granted month, so the old rules can read it: its
-- holder then has that long to pay rent. Refunds made going up stay made.
UPDATE discordsh.vanities
   SET paid_until = NOW() + INTERVAL '30 days',
       free_until = NOW() + INTERVAL '30 days',
       updated_at = NOW()
 WHERE NOT isfinite(paid_until);

COMMENT ON TABLE discordsh.vanities IS
    'A rented discord.sh/<name>. Its holder is the account holding the live discordsh_vanity item with this ref.';

CREATE OR REPLACE FUNCTION discordsh.vanity_rent(p_name TEXT)
RETURNS BIGINT
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT CASE char_length(p_name) WHEN 2 THEN 1000 WHEN 3 THEN 300 ELSE 100 END::BIGINT
$$;
COMMENT ON FUNCTION discordsh.vanity_rent(TEXT) IS
    'Credits per 30 days for a name: shorter names are scarcer.';

CREATE OR REPLACE FUNCTION discordsh.trg_vanity_listing_guard()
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

CREATE OR REPLACE FUNCTION discordsh.service_vanity_check(p_name TEXT)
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
            format('discord.sh/%s is free: %s credits a month.', v_name, discordsh.vanity_rent(v_name));
    END IF;
END;
$$;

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
    IF p_listing_id IS NOT NULL AND NOT discordsh.vanity_can_point(p_user_id, p_listing_id) THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That listing is not yours.';
        RETURN;
    END IF;

    v_account := wallet.ensure_user_account(p_user_id);
    v_rent := discordsh.vanity_rent(v_name);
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

CREATE OR REPLACE FUNCTION discordsh.service_vanity_renew(
    p_user_id         UUID,
    p_name            TEXT,
    p_months          INTEGER DEFAULT 1,
    p_idempotency_key UUID DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, name TEXT, paid_until TIMESTAMPTZ, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_name  TEXT := lower(btrim(coalesce(p_name, '')));
    v_key   UUID := coalesce(p_idempotency_key, gen_random_uuid());
    v_cost  BIGINT;
    v_until TIMESTAMPTZ;
    v_row   discordsh.vanities%ROWTYPE;
    h       RECORD;
BEGIN
    IF p_months IS NULL OR p_months NOT BETWEEN 1 AND 12 THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'Renew for 1 to 12 months.';
        RETURN;
    END IF;
    PERFORM discordsh.vanity_lock(v_name);
    SELECT * INTO v_row FROM discordsh.vanities v WHERE v.name = v_name;
    SELECT * INTO h FROM discordsh.vanity_holder(v_name);
    IF v_row.name IS NULL OR h.user_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name is not yours.';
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
                      AND l.delta = -(discordsh.vanity_rent(v_name) * p_months)) THEN
            RETURN QUERY SELECT true, v_name, v_row.paid_until,
                format('discord.sh/%s is paid until %s.', v_name,
                       to_char(v_row.paid_until AT TIME ZONE 'UTC', 'FMDD Mon YYYY'));
        ELSE
            RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
                'That request was already used for something else; try again.';
        END IF;
        RETURN;
    END IF;
    IF discordsh.vanity_state(v_row.paid_until) = 'lapsed' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ, 'That name has been released.';
        RETURN;
    END IF;

    v_cost := discordsh.vanity_rent(v_name) * p_months;
    BEGIN
        PERFORM wallet.service_debit(h.account_id, 'credits', v_cost, 'purchase',
            format('discord.sh/%s: %s month(s)', v_name, p_months),
            'discordsh_vanity:' || v_name, NULL, v_key);
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, v_name, NULL::TIMESTAMPTZ,
            format('Not enough credits: %s month(s) of discord.sh/%s costs %s credits.',
                   p_months, v_name, v_cost);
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
    RETURN QUERY SELECT true,
        CASE WHEN p_listing_id IS NULL THEN format('discord.sh/%s points nowhere now.', v_name)
             ELSE format('discord.sh/%s points at your listing.', v_name) END;
END;
$$;

CREATE OR REPLACE FUNCTION discordsh.service_vanity_mine(p_user_id UUID)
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
           v.paid_until,
           discordsh.vanity_state(v.paid_until),
           discordsh.vanity_rent(v.name),
           i.state = 'listing_escrow',
           i.id
      FROM inventory.item i
      JOIN wallet.account a ON a.id = i.owner_account
      JOIN discordsh.vanities v ON v.name = i.ref
      LEFT JOIN discordsh.listings l ON l.listing_id = v.listing_id
     WHERE i.kind = 'discordsh_vanity'
       AND i.state IN ('held', 'listing_escrow')
       AND a.kind = 'user'
       AND a.user_id = p_user_id
     ORDER BY v.name
$$;

CREATE OR REPLACE FUNCTION discordsh.service_vanity_resolve(p_name TEXT)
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
       AND NOW() < v.paid_until + INTERVAL '7 days'
$$;

CREATE OR REPLACE FUNCTION discordsh.service_staff_vanity_reclaim(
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
    v_paid   INTERVAL;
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
    v_paid := v_row.paid_until - GREATEST(NOW(), coalesce(v_row.free_until, NOW()));
    IF h.account_id IS NOT NULL AND v_paid > INTERVAL '0' THEN
        v_refund := floor(discordsh.vanity_rent(v_name)
                          * extract(epoch FROM v_paid)
                          / extract(epoch FROM INTERVAL '30 days'))::BIGINT;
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

DROP FUNCTION discordsh.service_vanity_sweep(INTEGER);
CREATE FUNCTION discordsh.service_vanity_sweep(p_limit INTEGER DEFAULT 200)
RETURNS TABLE(unlisted INTEGER, released INTEGER, skipped INTEGER)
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
    v_limit    INTEGER := LEAST(GREATEST(coalesce(p_limit, 200), 1), 1000);
BEGIN
    FOR r IN
        SELECT v.name FROM discordsh.vanities v
         WHERE NOW() >= v.paid_until + INTERVAL '7 days'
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
            SELECT v.paid_until INTO v_until FROM discordsh.vanities v WHERE v.name = r.name;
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
         WHERE NOW() >= v.paid_until + INTERVAL '37 days'
            OR NOT EXISTS (SELECT 1 FROM discordsh.vanity_holder(v.name))
         ORDER BY v.paid_until
         LIMIT v_limit
    LOOP
        BEGIN
            IF NOT discordsh.vanity_try_lock(r.name) THEN
                v_skipped := v_skipped + 1;
                CONTINUE;
            END IF;
            SELECT v.paid_until INTO v_until FROM discordsh.vanities v WHERE v.name = r.name;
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

    RETURN QUERY SELECT v_unlisted, v_released, v_skipped;
END;
$$;

REVOKE ALL ON FUNCTION discordsh.service_vanity_sweep(INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_vanity_sweep(INTEGER) TO service_role;
ALTER FUNCTION discordsh.service_vanity_sweep(INTEGER) OWNER TO service_role;

DROP FUNCTION IF EXISTS discordsh.vanity_settle_free(TEXT);
DROP FUNCTION IF EXISTS discordsh.vanity_unused_rent(TEXT, TIMESTAMPTZ, TIMESTAMPTZ);
DROP FUNCTION IF EXISTS discordsh.vanity_until(TEXT, TEXT, TIMESTAMPTZ, TIMESTAMPTZ);
DROP FUNCTION IF EXISTS discordsh.vanity_points(TEXT, TEXT);
DROP FUNCTION IF EXISTS discordsh.vanity_rate(TEXT);
DROP FUNCTION IF EXISTS discordsh.vanity_free_cap();
DROP FUNCTION IF EXISTS discordsh.vanity_free_length();
