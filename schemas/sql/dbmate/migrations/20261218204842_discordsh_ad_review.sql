-- migrate:up

-- ============================================================
-- DISCORDSH — staff approve an ad, or reject it and refund it in full.
--
-- service_ad_book promises the refund. ad_close is the one way a booking ends
-- with its money back: it frees the weeks and refunds under the booking's own
-- key, the one a cancel uses, so no pair of endings refunds twice.
--
-- A retried booking answers only for the same slot and weeks, and not once
-- the booking has ended. The listing row is held while it is paid for.
--
-- Source of truth: schemas/sql/schema/discordsh/discordsh_ads.sql
-- Audit: docs/plans/discordsh-sql-audit/README.md (section 5)
-- Depends on: 20261218042030_discordsh_ad_booking
-- ============================================================

ALTER TABLE discordsh.moderation_log DROP CONSTRAINT moderation_log_action_valid;
ALTER TABLE discordsh.moderation_log ADD CONSTRAINT moderation_log_action_valid
    CHECK (action IN ('status', 'feature', 'review', 'report', 'vanity', 'ad'));

CREATE OR REPLACE FUNCTION discordsh.service_ad_book(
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

-- Ends a pending or approved booking, frees its weeks and refunds it in full.
-- A booking that already ended is left alone and returns 0.
CREATE FUNCTION discordsh.ad_close(
    p_booking_id TEXT,
    p_status     TEXT,
    p_reason     TEXT,
    p_staff_id   UUID DEFAULT NULL
)
RETURNS BIGINT
LANGUAGE plpgsql
SET search_path = ''
AS $$
DECLARE
    v_buyer UUID;
    v_paid  BIGINT;
BEGIN
    UPDATE discordsh.ad_bookings b
       SET status      = p_status,
           reason      = p_reason,
           reviewer_id = coalesce(p_staff_id, b.reviewer_id),
           reviewed_at = CASE WHEN p_staff_id IS NULL THEN b.reviewed_at ELSE NOW() END,
           updated_at  = NOW()
     WHERE b.booking_id = p_booking_id AND b.status IN ('pending', 'approved')
    RETURNING b.buyer_id, b.credits_paid INTO v_buyer, v_paid;
    IF NOT FOUND THEN
        RETURN 0;
    END IF;
    DELETE FROM discordsh.ad_booking_weeks w WHERE w.booking_id = p_booking_id;
    IF v_paid > 0 THEN
        PERFORM wallet.service_credit(wallet.ensure_user_account(v_buyer), 'credits',
            v_paid, 'refund', 'discord.sh ad ' || p_status,
            'discordsh_ad_refund:' || p_booking_id, NULL, discordsh.ad_refund_key(p_booking_id));
    END IF;
    RETURN v_paid;
END;
$$;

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

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'discordsh.ad_close(TEXT, TEXT, TEXT, UUID)',
        'discordsh.service_staff_ad_review(UUID, TEXT, BOOLEAN, TEXT)'
    ] LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO service_role', f);
        EXECUTE format('ALTER FUNCTION %s OWNER TO service_role', f);
    END LOOP;
END;
$$;

-- migrate:down

DROP FUNCTION IF EXISTS discordsh.service_staff_ad_review(UUID, TEXT, BOOLEAN, TEXT);
DROP FUNCTION IF EXISTS discordsh.ad_close(TEXT, TEXT, TEXT, UUID);

CREATE OR REPLACE FUNCTION discordsh.service_ad_book(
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

-- The staff log keeps its ad rows: the old check comes back NOT VALID.
ALTER TABLE discordsh.moderation_log DROP CONSTRAINT moderation_log_action_valid;
ALTER TABLE discordsh.moderation_log ADD CONSTRAINT moderation_log_action_valid
    CHECK (action IN ('status', 'feature', 'review', 'report', 'vanity')) NOT VALID;
