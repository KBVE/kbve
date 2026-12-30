-- migrate:up

-- The discordsh audit's A2 and D1 (docs/plans/discordsh-sql-audit): the staff
-- queue, the takedown and the sweep that steps 3 and 5 of the ad slots plan
-- name, and a deleted listing refunding its ads instead of erasing them.

ALTER TABLE discordsh.ad_bookings
    DROP CONSTRAINT ad_bookings_status_valid,
    ADD CONSTRAINT ad_bookings_status_valid
        CHECK (status IN ('pending', 'approved', 'rejected', 'cancelled', 'taken_down', 'ended')),
    ADD COLUMN started_at TIMESTAMPTZ;

-- D1: a booking outlives its listing, so what was paid and refunded stays on record.
ALTER TABLE discordsh.ad_bookings
    ALTER COLUMN listing_id DROP NOT NULL,
    DROP CONSTRAINT ad_bookings_listing_id_fkey,
    ADD CONSTRAINT ad_bookings_listing_id_fkey
        FOREIGN KEY (listing_id) REFERENCES discordsh.listings (listing_id) ON DELETE SET NULL;

CREATE INDEX ad_bookings_live_idx ON discordsh.ad_bookings (first_week) WHERE status = 'approved';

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
DROP FUNCTION discordsh.ad_close(TEXT, TEXT, TEXT, UUID);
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
        'discordsh.ad_unused(discordsh.ad_bookings)',
        'discordsh.ad_close(TEXT, TEXT, TEXT, UUID, BIGINT)',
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

-- migrate:down

DROP TRIGGER trg_discordsh_listing_delete_ends_ads ON discordsh.listings;
DROP FUNCTION discordsh.trg_listing_delete_ends_ads();
DROP FUNCTION discordsh.service_ad_sweep();
DROP FUNCTION discordsh.service_staff_ad_takedown(UUID, TEXT, TEXT, BOOLEAN);
DROP FUNCTION discordsh.service_staff_ad_queue(UUID, INTEGER);
DROP FUNCTION discordsh.ad_listing_ok(discordsh.ad_bookings);

DROP FUNCTION discordsh.ad_close(TEXT, TEXT, TEXT, UUID, BIGINT);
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
REVOKE ALL ON FUNCTION discordsh.ad_close(TEXT, TEXT, TEXT, UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.ad_close(TEXT, TEXT, TEXT, UUID) TO service_role;
ALTER FUNCTION discordsh.ad_close(TEXT, TEXT, TEXT, UUID) OWNER TO service_role;

DROP FUNCTION discordsh.ad_unused(discordsh.ad_bookings);
DROP INDEX discordsh.ad_bookings_live_idx;

-- The old shape has no ended status and no booking without its listing.
DELETE FROM discordsh.ad_bookings WHERE listing_id IS NULL;
UPDATE discordsh.ad_bookings SET status = 'approved' WHERE status = 'ended';

ALTER TABLE discordsh.ad_bookings
    DROP CONSTRAINT ad_bookings_listing_id_fkey,
    ADD CONSTRAINT ad_bookings_listing_id_fkey
        FOREIGN KEY (listing_id) REFERENCES discordsh.listings (listing_id) ON DELETE CASCADE,
    ALTER COLUMN listing_id SET NOT NULL;

ALTER TABLE discordsh.ad_bookings
    DROP COLUMN started_at,
    DROP CONSTRAINT ad_bookings_status_valid,
    ADD CONSTRAINT ad_bookings_status_valid
        CHECK (status IN ('pending', 'approved', 'rejected', 'cancelled', 'taken_down'));
