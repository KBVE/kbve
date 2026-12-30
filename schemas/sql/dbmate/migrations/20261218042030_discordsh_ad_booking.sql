-- migrate:up

-- ============================================================
-- DISCORDSH — ad booking: the calendar, booking and cancelling.
--
-- A booking is paid for when it is made, under a lock per slot and week, so
-- a place is either sold or free. Locks are taken buyer, then listing, then
-- each slot-week in ascending order, so overlapping bookings cannot deadlock.
-- The click's key is the debit's key and is kept on the booking, so a retry
-- answers with the booking it made. A cancel refunds under a key derived
-- from the booking, so a retried cancel cannot refund twice.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_ads.sql
-- Plan: docs/plans/discordsh-ad-slots/README.md (sections 3 and 4)
-- Depends on: 20261205103502_discordsh_ad_slots
-- ============================================================

ALTER TABLE discordsh.ad_bookings ADD COLUMN request_key UUID UNIQUE;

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
        IF v_prior.buyer_id = p_user_id AND v_prior.listing_id = p_listing_id THEN
            RETURN QUERY SELECT true, v_prior.booking_id, v_prior.credits_paid,
                'Booked. Staff review every ad before it runs; a rejected ad is refunded in full.';
        ELSE
            RETURN QUERY SELECT false, NULL::TEXT, 0::BIGINT,
                'That request was already used for something else; try again.';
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
    SELECT * INTO v_listing FROM discordsh.listings l WHERE l.listing_id = p_listing_id;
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
        'discordsh.service_ad_cancel(UUID, TEXT)'
    ] LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', f);
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', f);
    END LOOP;
END;
$$;

-- migrate:down

DROP FUNCTION IF EXISTS discordsh.service_ad_cancel(UUID, TEXT);
DROP FUNCTION IF EXISTS discordsh.service_ad_book(UUID, TEXT, TEXT, SMALLINT, DATE, INTEGER, TEXT, TEXT, UUID);
DROP FUNCTION IF EXISTS discordsh.service_ad_calendar(TEXT, SMALLINT);
DROP FUNCTION IF EXISTS discordsh.ad_refund_key(TEXT);
DROP FUNCTION IF EXISTS discordsh.ad_lock(SMALLINT, DATE);
DROP FUNCTION IF EXISTS discordsh.ad_this_week();
ALTER TABLE discordsh.ad_bookings DROP COLUMN IF EXISTS request_key;
