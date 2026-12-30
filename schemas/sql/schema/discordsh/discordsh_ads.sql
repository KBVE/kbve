-- ============================================================
-- DISCORDSH — ad slots: labelled places on the site, sold by the week.
--
-- A slot is a surface (home rail, /servers/, /bots/, or one category) with a
-- number of places and a credit price per week. A booking points at one of
-- the buyer's listings for one to four Monday-to-Monday weeks. Each week it
-- holds takes a row in ad_booking_weeks, whose key is what stops a slot
-- selling more places than it has. Every slot starts inactive.
--
-- Mirror of dbmate/migrations/20261205103502_discordsh_ad_slots.sql,
-- 20261218042030_discordsh_ad_booking.sql,
-- 20261218204842_discordsh_ad_review.sql and
-- 20261219011928_discordsh_ad_staff.sql.
-- ============================================================

CREATE TABLE discordsh.ad_slots (
    slot_id         SMALLINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    surface         TEXT NOT NULL
                    CONSTRAINT ad_slots_surface_valid
                    CHECK (surface IN ('home', 'servers', 'bots', 'category')),
    -- 12 is NSFW, which carries no ads.
    category        SMALLINT CHECK (category BETWEEN 1 AND 11),
    capacity        SMALLINT NOT NULL CHECK (capacity BETWEEN 1 AND 10),
    price_per_week  BIGINT NOT NULL CHECK (price_per_week > 0),
    active          BOOLEAN NOT NULL DEFAULT false,
    CONSTRAINT ad_slots_category_iff_surface CHECK ((surface = 'category') = (category IS NOT NULL))
);
COMMENT ON TABLE discordsh.ad_slots IS
    'A place ads are sold on: its surface, how many run at once, and credits per week.';

CREATE UNIQUE INDEX ad_slots_surface_category_uq
    ON discordsh.ad_slots (surface, COALESCE(category, 0));

CREATE TABLE discordsh.ad_bookings (
    booking_id    TEXT PRIMARY KEY DEFAULT public.gen_ulid(),
    slot_id       SMALLINT NOT NULL REFERENCES discordsh.ad_slots (slot_id),
    -- A booking outlives its listing, so what was paid and refunded stays on record.
    listing_id    TEXT REFERENCES discordsh.listings (listing_id) ON DELETE SET NULL,
    buyer_id      UUID NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    first_week    DATE NOT NULL,
    last_week     DATE NOT NULL,
    headline      TEXT NOT NULL CHECK (char_length(headline) BETWEEN 1 AND 60),
    blurb         TEXT NOT NULL CHECK (char_length(blurb) BETWEEN 1 AND 120),
    status        TEXT NOT NULL DEFAULT 'pending'
                  CONSTRAINT ad_bookings_status_valid
                  CHECK (status IN ('pending', 'approved', 'rejected', 'cancelled', 'taken_down', 'ended')),
    credits_paid  BIGINT NOT NULL CHECK (credits_paid >= 0),
    reviewer_id   UUID REFERENCES auth.users (id) ON DELETE SET NULL,
    reviewed_at   TIMESTAMPTZ,
    reason        TEXT CHECK (char_length(reason) BETWEEN 1 AND 500),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at    TIMESTAMPTZ,
    request_key   UUID UNIQUE,
    started_at    TIMESTAMPTZ,
    CONSTRAINT ad_bookings_weeks_valid CHECK (
        extract(isodow FROM first_week) = 1
        AND extract(isodow FROM last_week) = 1
        AND last_week BETWEEN first_week AND first_week + 21
    ),
    UNIQUE (booking_id, slot_id)
);
COMMENT ON TABLE discordsh.ad_bookings IS
    'An ad bought for one of the buyer''s listings, one to four weeks on one slot, reviewed by staff before it runs.';

CREATE INDEX ad_bookings_slot_id_fkey_idx ON discordsh.ad_bookings (slot_id, first_week);
CREATE INDEX ad_bookings_listing_id_fkey_idx ON discordsh.ad_bookings (listing_id);
CREATE INDEX ad_bookings_buyer_id_fkey_idx ON discordsh.ad_bookings (buyer_id, created_at DESC);
CREATE INDEX ad_bookings_reviewer_id_fkey_idx ON discordsh.ad_bookings (reviewer_id);
CREATE INDEX ad_bookings_queue_idx ON discordsh.ad_bookings (first_week) WHERE status = 'pending';
CREATE INDEX ad_bookings_live_idx ON discordsh.ad_bookings (first_week) WHERE status = 'approved';

CREATE TABLE discordsh.ad_booking_weeks (
    slot_id     SMALLINT NOT NULL,
    week        DATE NOT NULL CHECK (extract(isodow FROM week) = 1),
    place       SMALLINT NOT NULL CHECK (place >= 1),
    booking_id  TEXT NOT NULL,
    PRIMARY KEY (slot_id, week, place),
    UNIQUE (booking_id, week),
    FOREIGN KEY (booking_id, slot_id)
        REFERENCES discordsh.ad_bookings (booking_id, slot_id) ON DELETE CASCADE
);
COMMENT ON TABLE discordsh.ad_booking_weeks IS
    'The place a pending or approved booking holds in each of its weeks. A booking that stops holding them loses its rows.';

CREATE FUNCTION discordsh.trg_ad_booking_week_fits()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM discordsh.ad_bookings b
         WHERE b.booking_id = NEW.booking_id
           AND NEW.week BETWEEN b.first_week AND b.last_week
    ) THEN
        RAISE EXCEPTION 'week % is outside booking %', NEW.week, NEW.booking_id
            USING ERRCODE = '23514';
    END IF;
    IF NEW.place > (SELECT s.capacity FROM discordsh.ad_slots s WHERE s.slot_id = NEW.slot_id) THEN
        RAISE EXCEPTION 'slot % has no place %', NEW.slot_id, NEW.place
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER discordsh_ad_booking_week_fits
    BEFORE INSERT OR UPDATE ON discordsh.ad_booking_weeks
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_ad_booking_week_fits();

REVOKE ALL ON FUNCTION discordsh.trg_ad_booking_week_fits() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.trg_ad_booking_week_fits() TO service_role;
ALTER FUNCTION discordsh.trg_ad_booking_week_fits() OWNER TO service_role;

ALTER TABLE discordsh.ad_slots ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.ad_bookings ENABLE ROW LEVEL SECURITY;
ALTER TABLE discordsh.ad_booking_weeks ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON discordsh.ad_slots, discordsh.ad_bookings, discordsh.ad_booking_weeks
    FROM PUBLIC, anon, authenticated, service_role;
GRANT SELECT, INSERT, UPDATE, DELETE ON discordsh.ad_slots, discordsh.ad_bookings, discordsh.ad_booking_weeks
    TO service_role;

-- Starting prices from the plan; to be set from traffic before item 10 opens sales.
INSERT INTO discordsh.ad_slots (surface, category, capacity, price_per_week)
VALUES ('home', NULL, 3, 2000), ('servers', NULL, 1, 1000), ('bots', NULL, 1, 1000);
INSERT INTO discordsh.ad_slots (surface, category, capacity, price_per_week)
SELECT 'category', c, 1, 300 FROM generate_series(1, 11) AS c;

-- Booking: paid when made, under a lock per slot and week. Locks go buyer,
-- listing, then slot-weeks ascending.

CREATE FUNCTION discordsh.ad_this_week()
RETURNS DATE
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT date_trunc('week', NOW() AT TIME ZONE 'UTC')::DATE
$$;

CREATE FUNCTION discordsh.ad_lock(p_slot_id SMALLINT, p_week DATE)
RETURNS VOID
LANGUAGE sql
SET search_path = ''
AS $$
    SELECT pg_advisory_xact_lock(
        hashtextextended('discordsh_ad:' || p_slot_id || ':' || to_char(p_week, 'YYYY-MM-DD'), 0))
$$;

CREATE FUNCTION discordsh.ad_refund_key(p_booking_id TEXT)
RETURNS UUID
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT md5('discordsh_ad_refund:' || p_booking_id)::UUID
$$;

-- Weeks on sale run from next Monday to eight weeks ahead.
CREATE FUNCTION discordsh.service_ad_calendar(
    p_surface  TEXT DEFAULT NULL,
    p_category SMALLINT DEFAULT NULL
)
RETURNS TABLE(
    slot_id        SMALLINT,
    surface        TEXT,
    category       SMALLINT,
    price_per_week BIGINT,
    week           DATE,
    capacity       SMALLINT,
    taken          INTEGER
)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT s.slot_id, s.surface, s.category, s.price_per_week, w.week::DATE, s.capacity,
           (SELECT count(*)::INTEGER FROM discordsh.ad_booking_weeks bw
             WHERE bw.slot_id = s.slot_id AND bw.week = w.week::DATE)
      FROM discordsh.ad_slots s
     CROSS JOIN generate_series((discordsh.ad_this_week() + 7)::TIMESTAMP,
                                (discordsh.ad_this_week() + 56)::TIMESTAMP,
                                INTERVAL '7 days') AS w(week)
     WHERE s.active
       AND (p_surface IS NULL OR s.surface = p_surface)
       AND (p_category IS NULL OR s.category = p_category)
     ORDER BY s.slot_id, w.week
$$;

CREATE FUNCTION discordsh.service_ad_book(
    p_user_id         UUID,
    p_listing_id      TEXT,
    p_surface         TEXT,
    p_category        SMALLINT,
    p_first_week      DATE,
    p_weeks           INTEGER,
    p_headline        TEXT,
    p_blurb           TEXT,
    p_idempotency_key UUID DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, booking_id TEXT, credits_paid BIGINT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_headline TEXT := btrim(coalesce(p_headline, ''));
    v_blurb    TEXT := btrim(coalesce(p_blurb, ''));
    v_this     DATE := discordsh.ad_this_week();
    v_key      UUID := coalesce(p_idempotency_key, gen_random_uuid());
    v_id       TEXT := public.gen_ulid();
    v_last     DATE;
    v_slot     discordsh.ad_slots%ROWTYPE;
    v_listing  discordsh.listings%ROWTYPE;
    v_prior    discordsh.ad_bookings%ROWTYPE;
    v_held     INTEGER;
    v_cost     BIGINT;
    v_week     DATE;
    v_place    SMALLINT;
    v_places   SMALLINT[] := '{}';
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'Sign in to book an ad.';
        RETURN;
    END IF;
    IF p_weeks IS NULL OR p_weeks NOT BETWEEN 1 AND 4 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'Book 1 to 4 weeks.';
        RETURN;
    END IF;
    IF p_first_week IS NULL OR extract(isodow FROM p_first_week) <> 1 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'An ad week starts on a Monday.';
        RETURN;
    END IF;
    IF p_first_week <= v_this THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
            format('The first week on sale starts %s.', to_char(v_this + 7, 'FMDD Mon YYYY'));
        RETURN;
    END IF;
    v_last := p_first_week + 7 * (p_weeks - 1);
    IF v_last > v_this + 56 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'Ads can be booked up to eight weeks ahead.';
        RETURN;
    END IF;
    IF char_length(v_headline) NOT BETWEEN 1 AND 60 OR NOT discordsh.is_safe_text(v_headline) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'A headline is 1 to 60 characters of plain text.';
        RETURN;
    END IF;
    IF char_length(v_blurb) NOT BETWEEN 1 AND 120 OR NOT discordsh.is_safe_text(v_blurb) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'A blurb is 1 to 120 characters of plain text.';
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('discordsh_ad_user:' || p_user_id::TEXT, 0));

    SELECT * INTO v_prior FROM discordsh.ad_bookings b WHERE b.request_key = v_key;
    IF FOUND THEN
        IF v_prior.buyer_id <> p_user_id OR v_prior.listing_id IS DISTINCT FROM p_listing_id
           OR v_prior.first_week <> p_first_week OR v_prior.last_week <> v_last
           OR NOT EXISTS (
               SELECT 1 FROM discordsh.ad_slots s
                WHERE s.slot_id = v_prior.slot_id AND s.surface = p_surface
                  AND s.category IS NOT DISTINCT FROM (CASE WHEN p_surface = 'category' THEN p_category END)
           ) THEN
            RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
                'That request was already used for something else; try again.';
        ELSIF v_prior.status NOT IN ('pending', 'approved') THEN
            RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'That booking has ended; start a new one.';
        ELSE
            RETURN QUERY SELECT true, v_prior.booking_id, v_prior.credits_paid,
                'Booked. Staff review every ad before it runs; a rejected ad is refunded in full.';
        END IF;
        RETURN;
    END IF;
    IF EXISTS (SELECT 1 FROM wallet.ledger l WHERE l.idempotency_key = v_key) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
            'That request was already used for something else; try again.';
        RETURN;
    END IF;

    SELECT * INTO v_slot FROM discordsh.ad_slots s
     WHERE s.surface = p_surface
       AND s.category IS NOT DISTINCT FROM (CASE WHEN p_surface = 'category' THEN p_category END)
       AND s.active;
    IF NOT FOUND THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'Ads are not on sale there.';
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('discordsh_ad_listing:' || coalesce(p_listing_id, ''), 0));
    -- Held to commit, so the owner and status checked here are the ones paid for.
    SELECT * INTO v_listing FROM discordsh.listings l WHERE l.listing_id = p_listing_id FOR SHARE;
    IF NOT FOUND OR v_listing.owner_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'That listing is not yours.';
        RETURN;
    END IF;
    IF v_listing.status <> 1 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'Only a live listing can be advertised.';
        RETURN;
    END IF;
    IF 12 = ANY (v_listing.categories) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'An NSFW listing cannot be advertised.';
        RETURN;
    END IF;
    IF (v_slot.surface = 'servers' AND v_listing.kind <> 'server')
       OR (v_slot.surface = 'bots' AND v_listing.kind <> 'bot') THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
            format('Only a %s can be advertised on /%s/.', rtrim(v_slot.surface, 's'), v_slot.surface);
        RETURN;
    END IF;
    IF v_slot.surface = 'category' AND NOT (v_slot.category = ANY (v_listing.categories)) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT, 'That listing is not in this category.';
        RETURN;
    END IF;

    -- One running ad per surface and four weeks ahead, per account and per
    -- listing; a server's listing is its guild.
    IF EXISTS (
        SELECT 1 FROM discordsh.ad_bookings b
          JOIN discordsh.ad_slots s ON s.slot_id = b.slot_id
         WHERE (b.buyer_id = p_user_id OR b.listing_id = p_listing_id)
           AND b.status IN ('pending', 'approved')
           AND s.surface = v_slot.surface
           AND b.first_week <= v_last AND b.last_week >= p_first_week
    ) THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
            'You already have an ad on this surface in those weeks.';
        RETURN;
    END IF;
    SELECT count(*) INTO v_held
      FROM discordsh.ad_booking_weeks w
      JOIN discordsh.ad_bookings b ON b.booking_id = w.booking_id
     WHERE b.buyer_id = p_user_id AND w.week > v_this;
    IF v_held + p_weeks > 4 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
            format('An account can hold 4 weeks of ads ahead; you hold %s.', v_held);
        RETURN;
    END IF;
    SELECT count(*) INTO v_held
      FROM discordsh.ad_booking_weeks w
      JOIN discordsh.ad_bookings b ON b.booking_id = w.booking_id
     WHERE b.listing_id = p_listing_id AND w.week > v_this;
    IF v_held + p_weeks > 4 THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
            format('A listing can hold 4 weeks of ads ahead; this one holds %s.', v_held);
        RETURN;
    END IF;

    FOR v_week IN SELECT g::DATE FROM generate_series(p_first_week::TIMESTAMP, v_last::TIMESTAMP, INTERVAL '7 days') AS g LOOP
        PERFORM discordsh.ad_lock(v_slot.slot_id, v_week);
        SELECT min(p)::SMALLINT INTO v_place
          FROM generate_series(1, v_slot.capacity::INTEGER) AS p
         WHERE NOT EXISTS (SELECT 1 FROM discordsh.ad_booking_weeks w
                            WHERE w.slot_id = v_slot.slot_id AND w.week = v_week AND w.place = p);
        IF v_place IS NULL THEN
            RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
                format('The week of %s is sold out.', to_char(v_week, 'FMDD Mon YYYY'));
            RETURN;
        END IF;
        v_places := v_places || v_place;
    END LOOP;

    v_cost := v_slot.price_per_week * p_weeks;
    BEGIN
        PERFORM wallet.service_debit(wallet.ensure_user_account(p_user_id), 'credits', v_cost, 'purchase',
            format('discord.sh ad: %s week(s) from %s', p_weeks, to_char(p_first_week, 'FMDD Mon YYYY')),
            'discordsh_ad:' || v_id, NULL, v_key);
    EXCEPTION WHEN SQLSTATE '53100' THEN
        RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
            format('Not enough credits: this ad costs %s credits.', v_cost);
        RETURN;
    END;

    INSERT INTO discordsh.ad_bookings
        (booking_id, slot_id, listing_id, buyer_id, first_week, last_week,
         headline, blurb, credits_paid, request_key)
    VALUES (v_id, v_slot.slot_id, p_listing_id, p_user_id, p_first_week, v_last,
            v_headline, v_blurb, v_cost, v_key);
    INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
    SELECT v_slot.slot_id, p_first_week + 7 * (i - 1)::INTEGER, place, v_id
      FROM unnest(v_places) WITH ORDINALITY AS u(place, i);

    RETURN QUERY SELECT true, v_id, v_cost,
        'Booked. Staff review every ad before it runs; a rejected ad is refunded in full.';
END;
$$;

-- Cancelling refunds in full until 48 hours before the first week starts.
CREATE FUNCTION discordsh.service_ad_cancel(
    p_user_id    UUID,
    p_booking_id TEXT
)
RETURNS TABLE(success BOOLEAN, refunded BIGINT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
#variable_conflict use_column
DECLARE
    v_b    discordsh.ad_bookings%ROWTYPE;
    v_week DATE;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Sign in to cancel an ad.';
        RETURN;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('discordsh_ad_user:' || p_user_id::TEXT, 0));
    SELECT * INTO v_b FROM discordsh.ad_bookings b WHERE b.booking_id = p_booking_id FOR UPDATE;
    IF NOT FOUND OR v_b.buyer_id IS DISTINCT FROM p_user_id THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'That booking is not yours.';
        RETURN;
    END IF;
    IF v_b.status = 'cancelled' THEN
        RETURN QUERY SELECT true, v_b.credits_paid, 'That booking is cancelled and refunded.';
        RETURN;
    END IF;
    IF v_b.status NOT IN ('pending', 'approved') THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'That booking has ended.';
        RETURN;
    END IF;
    IF NOW() >= (v_b.first_week::TIMESTAMP AT TIME ZONE 'UTC') - INTERVAL '48 hours' THEN
        RETURN QUERY SELECT false, 0::BIGINT,
            'An ad can be cancelled until 48 hours before its first week starts.';
        RETURN;
    END IF;

    FOR v_week IN SELECT g::DATE FROM generate_series(v_b.first_week::TIMESTAMP, v_b.last_week::TIMESTAMP, INTERVAL '7 days') AS g LOOP
        PERFORM discordsh.ad_lock(v_b.slot_id, v_week);
    END LOOP;
    DELETE FROM discordsh.ad_booking_weeks w WHERE w.booking_id = v_b.booking_id;
    UPDATE discordsh.ad_bookings b
       SET status = 'cancelled', updated_at = NOW()
     WHERE b.booking_id = v_b.booking_id;
    IF v_b.credits_paid > 0 THEN
        PERFORM wallet.service_credit(wallet.ensure_user_account(v_b.buyer_id), 'credits',
            v_b.credits_paid, 'refund', 'discord.sh ad cancelled',
            'discordsh_ad_refund:' || v_b.booking_id, NULL, discordsh.ad_refund_key(v_b.booking_id));
    END IF;

    RETURN QUERY SELECT true, v_b.credits_paid,
        format('Cancelled; %s credits are back in your wallet.', v_b.credits_paid);
END;
$$;

-- What is left of a booking's paid time: all of it before its first week
-- starts, then by the second until its last week ends.
CREATE FUNCTION discordsh.ad_unused(p_b discordsh.ad_bookings)
RETURNS BIGINT
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT CASE
        WHEN NOW() < p_b.first_week::TIMESTAMP AT TIME ZONE 'UTC' THEN p_b.credits_paid
        ELSE GREATEST(0, floor(p_b.credits_paid
            * extract(epoch FROM (p_b.last_week + 7)::TIMESTAMP AT TIME ZONE 'UTC' - NOW())
            / extract(epoch FROM make_interval(days => p_b.last_week + 7 - p_b.first_week))))::BIGINT
    END
$$;

-- Ends a pending or approved booking, frees its weeks and refunds p_refund,
-- or all of it when that is NULL. A booking that already ended is left alone
-- and returns 0.
CREATE FUNCTION discordsh.ad_close(
    p_booking_id TEXT,
    p_status     TEXT,
    p_reason     TEXT,
    p_staff_id   UUID DEFAULT NULL,
    p_refund     BIGINT DEFAULT NULL
)
RETURNS BIGINT
LANGUAGE plpgsql
SET search_path = ''
AS $$
DECLARE
    v_buyer  UUID;
    v_refund BIGINT;
BEGIN
    UPDATE discordsh.ad_bookings b
       SET status      = p_status,
           reason      = p_reason,
           reviewer_id = coalesce(p_staff_id, b.reviewer_id),
           reviewed_at = CASE WHEN p_staff_id IS NULL THEN b.reviewed_at ELSE NOW() END,
           updated_at  = NOW()
     WHERE b.booking_id = p_booking_id AND b.status IN ('pending', 'approved')
    RETURNING b.buyer_id, LEAST(b.credits_paid, GREATEST(0, coalesce(p_refund, b.credits_paid)))
         INTO v_buyer, v_refund;
    IF NOT FOUND THEN
        RETURN 0;
    END IF;
    DELETE FROM discordsh.ad_booking_weeks w WHERE w.booking_id = p_booking_id;
    IF v_refund > 0 THEN
        PERFORM wallet.service_credit(wallet.ensure_user_account(v_buyer), 'credits',
            v_refund, 'refund', 'discord.sh ad ' || replace(p_status, '_', ' '),
            'discordsh_ad_refund:' || p_booking_id, NULL, discordsh.ad_refund_key(p_booking_id));
    END IF;
    RETURN v_refund;
END;
$$;

-- An ad can run while its listing is live, its buyer's, not NSFW, and still
-- of the kind or category its slot sells to.
CREATE FUNCTION discordsh.ad_listing_ok(p_b discordsh.ad_bookings)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1 FROM discordsh.listings l
          JOIN discordsh.ad_slots s ON s.slot_id = p_b.slot_id
         WHERE l.listing_id = p_b.listing_id AND l.owner_id = p_b.buyer_id
           AND l.status = 1 AND NOT (12 = ANY (l.categories))
           AND (s.surface <> 'servers' OR l.kind = 'server')
           AND (s.surface <> 'bots' OR l.kind = 'bot')
           AND (s.surface <> 'category' OR s.category = ANY (l.categories))
    )
$$;

-- Staff approve a pending ad, or reject it with a reason and a full refund.
CREATE FUNCTION discordsh.service_staff_ad_review(
    p_staff_id   UUID,
    p_booking_id TEXT,
    p_approve    BOOLEAN,
    p_reason     TEXT DEFAULT NULL
)
RETURNS TABLE(success BOOLEAN, refunded BIGINT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_b        discordsh.ad_bookings%ROWTYPE;
    v_reason   TEXT := nullif(btrim(p_reason), '');
    v_refunded BIGINT := 0;
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Staff only.';
        RETURN;
    END IF;
    IF p_approve IS NULL THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Approve or reject the ad.';
        RETURN;
    END IF;
    IF NOT p_approve AND (v_reason IS NULL OR char_length(v_reason) NOT BETWEEN 3 AND 500
                          OR NOT discordsh.is_safe_text(v_reason)) THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Give a reason of 3 to 500 characters.';
        RETURN;
    END IF;

    -- Listing before booking, the order service_verify_server takes them in.
    PERFORM 1 FROM discordsh.listings l
      WHERE l.listing_id = (SELECT b.listing_id FROM discordsh.ad_bookings b WHERE b.booking_id = p_booking_id)
        FOR SHARE;
    SELECT * INTO v_b FROM discordsh.ad_bookings b WHERE b.booking_id = p_booking_id FOR UPDATE;
    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Booking not found.';
        RETURN;
    END IF;
    IF p_approve AND v_b.status = 'approved' THEN
        RETURN QUERY SELECT true, 0::BIGINT, 'That ad is approved.';
        RETURN;
    END IF;
    IF NOT p_approve AND v_b.status = 'rejected' THEN
        RETURN QUERY SELECT true, v_b.credits_paid, 'That ad is rejected and refunded.';
        RETURN;
    END IF;
    IF v_b.status <> 'pending' THEN
        RETURN QUERY SELECT false, 0::BIGINT, format('That ad is already %s.', replace(v_b.status, '_', ' '));
        RETURN;
    END IF;

    IF p_approve THEN
        IF v_b.first_week <= discordsh.ad_this_week() THEN
            RETURN QUERY SELECT false, 0::BIGINT, 'Its first week has started; reject it to refund the buyer.';
            RETURN;
        END IF;
        IF NOT EXISTS (
            SELECT 1 FROM discordsh.listings l
             WHERE l.listing_id = v_b.listing_id AND l.owner_id = v_b.buyer_id
               AND l.status = 1 AND NOT (12 = ANY (l.categories))
        ) THEN
            RETURN QUERY SELECT false, 0::BIGINT, 'Its listing can no longer be advertised; reject it to refund the buyer.';
            RETURN;
        END IF;
        UPDATE discordsh.ad_bookings b
           SET status = 'approved', reviewer_id = p_staff_id, reviewed_at = NOW(),
               reason = v_reason, updated_at = NOW()
         WHERE b.booking_id = p_booking_id;
    ELSE
        v_refunded := discordsh.ad_close(p_booking_id, 'rejected', v_reason, p_staff_id);
    END IF;

    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (v_b.listing_id, p_staff_id, 'ad',
            jsonb_build_object('booking_id', p_booking_id, 'buyer', v_b.buyer_id,
                               'op', CASE WHEN p_approve THEN 'approve' ELSE 'reject' END,
                               'reason', v_reason, 'refund', v_refunded));

    RETURN QUERY SELECT true, v_refunded,
        CASE WHEN p_approve THEN 'Approved.' ELSE format('Rejected; %s credits refunded.', v_refunded) END;
END;
$$;

-- Pending ads, earliest start first, with what staff weigh: the listing as it
-- is now, the buyer's past bookings and the listing's open reports.
CREATE FUNCTION discordsh.service_staff_ad_queue(
    p_staff_id UUID,
    p_limit    INTEGER DEFAULT 50
)
RETURNS TABLE(
    booking_id     TEXT,
    surface        TEXT,
    category       SMALLINT,
    listing_id     TEXT,
    listing_name   TEXT,
    listing_status SMALLINT,
    listing_ok     BOOLEAN,
    buyer_id       UUID,
    first_week     DATE,
    last_week      DATE,
    headline       TEXT,
    blurb          TEXT,
    credits_paid   BIGINT,
    created_at     TIMESTAMPTZ,
    buyer_ran      BIGINT,
    buyer_rejected BIGINT,
    buyer_taken    BIGINT,
    buyer_cancels  BIGINT,
    open_reports   BIGINT
)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RAISE EXCEPTION 'Staff only.' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY
    SELECT b.booking_id, s.surface, s.category, b.listing_id, l.name, l.status,
           discordsh.ad_listing_ok(b), b.buyer_id, b.first_week, b.last_week,
           b.headline, b.blurb, b.credits_paid, b.created_at,
           h.ran, h.rejected, h.taken, h.cancels,
           (SELECT count(*) FROM discordsh.reports r
             WHERE r.listing_id = b.listing_id AND r.resolved_at IS NULL)
      FROM discordsh.ad_bookings b
      JOIN discordsh.ad_slots s ON s.slot_id = b.slot_id
      LEFT JOIN discordsh.listings l ON l.listing_id = b.listing_id
      CROSS JOIN LATERAL (
          SELECT count(*) FILTER (WHERE o.started_at IS NOT NULL) AS ran,
                 count(*) FILTER (WHERE o.status = 'rejected') AS rejected,
                 count(*) FILTER (WHERE o.status = 'taken_down') AS taken,
                 count(*) FILTER (WHERE o.status = 'cancelled') AS cancels
            FROM discordsh.ad_bookings o
           WHERE o.buyer_id = b.buyer_id AND o.booking_id <> b.booking_id
      ) h
     WHERE b.status = 'pending'
     ORDER BY b.first_week, b.created_at
     LIMIT LEAST(GREATEST(coalesce(p_limit, 50), 1), 200);
END;
$$;

-- Staff take down an approved ad. A breach of the ad policy is not refunded;
-- otherwise the buyer gets back the time it did not run.
CREATE FUNCTION discordsh.service_staff_ad_takedown(
    p_staff_id   UUID,
    p_booking_id TEXT,
    p_reason     TEXT,
    p_breach     BOOLEAN
)
RETURNS TABLE(success BOOLEAN, refunded BIGINT, message TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_b        discordsh.ad_bookings%ROWTYPE;
    v_reason   TEXT := nullif(btrim(p_reason), '');
    v_refunded BIGINT;
BEGIN
    IF NOT discordsh.is_moderator(p_staff_id) THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Staff only.';
        RETURN;
    END IF;
    IF p_breach IS NULL THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Say whether the ad broke the policy.';
        RETURN;
    END IF;
    IF v_reason IS NULL OR char_length(v_reason) NOT BETWEEN 3 AND 500
       OR NOT discordsh.is_safe_text(v_reason) THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Give a reason of 3 to 500 characters.';
        RETURN;
    END IF;

    PERFORM 1 FROM discordsh.listings l
      WHERE l.listing_id = (SELECT b.listing_id FROM discordsh.ad_bookings b WHERE b.booking_id = p_booking_id)
        FOR SHARE;
    SELECT * INTO v_b FROM discordsh.ad_bookings b WHERE b.booking_id = p_booking_id FOR UPDATE;
    IF NOT FOUND THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'Booking not found.';
        RETURN;
    END IF;
    IF v_b.status = 'taken_down' THEN
        RETURN QUERY SELECT true, 0::BIGINT, 'That ad is taken down.';
        RETURN;
    END IF;
    IF v_b.status = 'pending' THEN
        RETURN QUERY SELECT false, 0::BIGINT, 'That ad is not approved; reject it instead.';
        RETURN;
    END IF;
    IF v_b.status <> 'approved' THEN
        RETURN QUERY SELECT false, 0::BIGINT, format('That ad is already %s.', replace(v_b.status, '_', ' '));
        RETURN;
    END IF;

    v_refunded := discordsh.ad_close(p_booking_id, 'taken_down', v_reason, p_staff_id,
        CASE WHEN p_breach THEN 0 ELSE discordsh.ad_unused(v_b) END);

    INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
    VALUES (v_b.listing_id, p_staff_id, 'ad',
            jsonb_build_object('booking_id', p_booking_id, 'buyer', v_b.buyer_id, 'op', 'takedown',
                               'breach', p_breach, 'reason', v_reason, 'refund', v_refunded));

    RETURN QUERY SELECT true, v_refunded, format('Taken down; %s credits refunded.', v_refunded);
END;
$$;

-- One pass of ballot's ad job. A pending ad still unreviewed 24 hours into
-- its first week is refunded in full. An approved ad in its weeks is taken
-- down when its listing can no longer carry it, refunded for the time left
-- unless the listing was banned; otherwise it starts, and it ends after its
-- last week. Listing before booking, as the other ad paths lock them.
CREATE FUNCTION discordsh.service_ad_sweep()
RETURNS TABLE(started BIGINT, ended BIGINT, refunded BIGINT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_this    DATE := discordsh.ad_this_week();
    v_id      TEXT;
    v_listing TEXT;
    v_b       discordsh.ad_bookings%ROWTYPE;
    v_banned  BOOLEAN;
    v_back    BIGINT;
    v_started BIGINT := 0;
    v_ended   BIGINT := 0;
    v_refunds BIGINT := 0;
BEGIN
    FOR v_id, v_listing IN
        SELECT b.booking_id, b.listing_id FROM discordsh.ad_bookings b
         WHERE (b.status = 'pending'
                AND NOW() >= (b.first_week::TIMESTAMP AT TIME ZONE 'UTC') + INTERVAL '24 hours')
            OR (b.status = 'approved' AND b.first_week <= v_this)
         ORDER BY b.booking_id
    LOOP
        IF v_listing IS NOT NULL THEN
            PERFORM 1 FROM discordsh.listings l WHERE l.listing_id = v_listing FOR SHARE SKIP LOCKED;
            CONTINUE WHEN NOT FOUND
                AND EXISTS (SELECT 1 FROM discordsh.listings l WHERE l.listing_id = v_listing);
        END IF;
        SELECT * INTO v_b FROM discordsh.ad_bookings b WHERE b.booking_id = v_id FOR UPDATE SKIP LOCKED;
        CONTINUE WHEN NOT FOUND OR v_b.listing_id IS DISTINCT FROM v_listing;

        IF v_b.status = 'pending'
           AND NOW() >= (v_b.first_week::TIMESTAMP AT TIME ZONE 'UTC') + INTERVAL '24 hours' THEN
            v_back := discordsh.ad_close(v_b.booking_id, 'rejected', 'Not reviewed in time; refunded in full.');
            INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
            VALUES (v_b.listing_id, NULL, 'ad',
                    jsonb_build_object('booking_id', v_b.booking_id, 'buyer', v_b.buyer_id,
                                       'op', 'expire', 'refund', v_back));
            v_refunds := v_refunds + 1;
        ELSIF v_b.status = 'approved' AND v_b.first_week <= v_this THEN
            IF NOT discordsh.ad_listing_ok(v_b) THEN
                v_banned := EXISTS (SELECT 1 FROM discordsh.listings l
                                     WHERE l.listing_id = v_b.listing_id AND l.status = 4);
                v_back := discordsh.ad_close(v_b.booking_id, 'taken_down',
                    CASE WHEN v_banned THEN 'Its listing was banned.'
                         ELSE 'Its listing can no longer carry this ad.' END,
                    NULL, CASE WHEN v_banned THEN 0 ELSE discordsh.ad_unused(v_b) END);
                INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
                VALUES (v_b.listing_id, NULL, 'ad',
                        jsonb_build_object('booking_id', v_b.booking_id, 'buyer', v_b.buyer_id,
                                           'op', 'takedown', 'breach', v_banned, 'refund', v_back));
                v_refunds := v_refunds + 1;
            ELSIF v_b.last_week < v_this THEN
                UPDATE discordsh.ad_bookings b
                   SET status = 'ended', started_at = coalesce(b.started_at, NOW()), updated_at = NOW()
                 WHERE b.booking_id = v_b.booking_id;
                DELETE FROM discordsh.ad_booking_weeks w WHERE w.booking_id = v_b.booking_id;
                v_ended := v_ended + 1;
            ELSIF v_b.started_at IS NULL THEN
                UPDATE discordsh.ad_bookings b
                   SET started_at = NOW(), updated_at = NOW()
                 WHERE b.booking_id = v_b.booking_id;
                v_started := v_started + 1;
            END IF;
        END IF;
    END LOOP;

    RETURN QUERY SELECT v_started, v_ended, v_refunds;
END;
$$;

-- D1: a listing deleted with ads booked refunds them as the sweep would:
-- the time left, nothing when it was banned, all of a pending one.
-- A cascade from a deleted user is left alone: the buyer's own bookings go
-- with them, and the sweep ends anyone else's.
CREATE FUNCTION discordsh.trg_listing_delete_ends_ads()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_b    discordsh.ad_bookings%ROWTYPE;
    v_back BIGINT;
BEGIN
    IF pg_catalog.pg_trigger_depth() > 1 THEN
        RETURN OLD;
    END IF;
    FOR v_b IN
        SELECT * FROM discordsh.ad_bookings b
         WHERE b.listing_id = OLD.listing_id AND b.status IN ('pending', 'approved')
         ORDER BY b.booking_id
           FOR UPDATE
    LOOP
        v_back := discordsh.ad_close(v_b.booking_id,
            CASE WHEN v_b.status = 'pending' THEN 'rejected' ELSE 'taken_down' END,
            'Its listing was deleted.', NULL,
            CASE WHEN v_b.status = 'pending' THEN NULL
                 WHEN OLD.status = 4 THEN 0
                 ELSE discordsh.ad_unused(v_b) END);
        INSERT INTO discordsh.moderation_log (listing_id, actor_id, action, detail)
        VALUES (NULL, NULL, 'ad',
                jsonb_build_object('booking_id', v_b.booking_id, 'buyer', v_b.buyer_id,
                                   'listing_id', OLD.listing_id, 'op', 'listing_deleted',
                                   'refund', v_back));
    END LOOP;
    RETURN OLD;
END;
$$;

CREATE TRIGGER trg_discordsh_listing_delete_ends_ads
    BEFORE DELETE ON discordsh.listings
    FOR EACH ROW EXECUTE FUNCTION discordsh.trg_listing_delete_ends_ads();

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.ad_this_week()',
        'discordsh.ad_lock(SMALLINT, DATE)',
        'discordsh.ad_refund_key(TEXT)',
        'discordsh.service_ad_calendar(TEXT, SMALLINT)',
        'discordsh.service_ad_book(UUID, TEXT, TEXT, SMALLINT, DATE, INTEGER, TEXT, TEXT, UUID)',
        'discordsh.service_ad_cancel(UUID, TEXT)',
        'discordsh.ad_close(TEXT, TEXT, TEXT, UUID, BIGINT)',
        'discordsh.service_staff_ad_review(UUID, TEXT, BOOLEAN, TEXT)',
        'discordsh.ad_unused(discordsh.ad_bookings)',
        'discordsh.ad_listing_ok(discordsh.ad_bookings)',
        'discordsh.service_staff_ad_queue(UUID, INTEGER)',
        'discordsh.service_staff_ad_takedown(UUID, TEXT, TEXT, BOOLEAN)',
        'discordsh.service_ad_sweep()',
        'discordsh.trg_listing_delete_ends_ads()'
    ] LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', f);
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', f);
    END LOOP;
END;
$$;
