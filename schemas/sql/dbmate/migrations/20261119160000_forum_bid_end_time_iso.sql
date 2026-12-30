-- migrate:up

-- Round 4 of docs/plans/sql-migration-audit: service_place_bid wrote end_time
-- back as TIMESTAMPTZ::TEXT ('2026-11-20 10:00:00+00'), which has no 'T', so
-- threads_auction_end_time_valid refused every bid on an auction that had an
-- end time. Both branches now write ISO 8601 in UTC.
CREATE OR REPLACE FUNCTION forum.service_place_bid(
    p_bidder_id UUID,
    p_thread_id TEXT,
    p_amount    BIGINT,
    p_currency  TEXT
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_bid_id           TEXT;
    v_current_bid      BIGINT;
    v_previous_bidder  UUID;
    v_min_increment    BIGINT;
    v_end_time         TIMESTAMPTZ;
    v_type             forum.thread_type;
    v_anti_snipe       BOOLEAN;
    v_anti_snipe_s     INTEGER;
    v_currency         TEXT;
    v_reserve          BIGINT;
    v_normalized_curr  TEXT;
BEGIN
    IF forum.is_user_banned(p_bidder_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    IF p_amount IS NULL OR p_amount <= 0 THEN
        RAISE EXCEPTION 'bid amount must be positive';
    END IF;
    IF p_currency IS NULL
       OR length(trim(p_currency)) < 2
       OR length(trim(p_currency)) > 16 THEN
        RAISE EXCEPTION 'invalid currency';
    END IF;

    -- Self-bidding lets the owner inflate their own auction.
    IF EXISTS (
        SELECT 1 FROM forum.threads
         WHERE id = p_thread_id AND author_id = p_bidder_id
    ) THEN
        RAISE EXCEPTION 'cannot bid on own auction';
    END IF;

    v_normalized_curr := lower(trim(p_currency));

    SELECT thread_type,
           (type_data->>'current_bid')::BIGINT,
           (type_data->>'current_bidder_id')::UUID,
           COALESCE((type_data->>'min_increment')::BIGINT, 1),
           (type_data->>'end_time')::TIMESTAMPTZ,
           COALESCE((type_data->>'anti_snipe_enabled')::BOOLEAN, FALSE),
           COALESCE((type_data->>'anti_snipe_extend_seconds')::INTEGER, 0),
           lower(trim(type_data->>'currency')),
           NULLIF(type_data->>'reserve_price','')::BIGINT
      INTO v_type, v_current_bid, v_previous_bidder,
           v_min_increment, v_end_time, v_anti_snipe, v_anti_snipe_s,
           v_currency, v_reserve
      FROM forum.threads
     WHERE id = p_thread_id
         FOR UPDATE;

    IF v_type IS NULL THEN
        RAISE EXCEPTION 'thread % not found', p_thread_id;
    END IF;
    IF v_type <> 'auction' THEN
        RAISE EXCEPTION 'thread % is not an auction (type = %)', p_thread_id, v_type;
    END IF;
    IF v_end_time IS NOT NULL AND v_end_time < NOW() THEN
        RAISE EXCEPTION 'auction % has ended at %', p_thread_id, v_end_time;
    END IF;
    -- Currency must match the auction's declared currency. Bidding in
    -- a different denomination would corrupt current_bid comparisons.
    IF v_currency IS NOT NULL AND v_currency <> v_normalized_curr THEN
        RAISE EXCEPTION 'bid currency % does not match auction currency %',
            v_normalized_curr, v_currency;
    END IF;
    IF p_amount < COALESCE(v_current_bid, 0) + v_min_increment THEN
        RAISE EXCEPTION 'bid % below minimum (current %, increment %)', p_amount, v_current_bid, v_min_increment;
    END IF;
    -- Reserve check: first bid that meets reserve clears it; later
    -- bids only need to top current_bid + increment.
    IF v_reserve IS NOT NULL
       AND v_current_bid IS NULL
       AND p_amount < v_reserve THEN
        RAISE EXCEPTION 'bid % below reserve %', p_amount, v_reserve;
    END IF;

    INSERT INTO forum.auction_bids (thread_id, bidder_id, amount, currency)
         VALUES (p_thread_id, p_bidder_id, p_amount, v_normalized_curr)
      RETURNING id INTO v_bid_id;

    UPDATE forum.threads
       SET type_data = type_data
            || jsonb_build_object(
                'current_bid', p_amount,
                'current_bidder_id', p_bidder_id::TEXT,
                'bid_count', COALESCE((type_data->>'bid_count')::INTEGER, 0) + 1,
                'end_time', CASE
                    WHEN v_anti_snipe AND v_end_time - NOW() < make_interval(secs => v_anti_snipe_s)
                        THEN to_char((NOW() + make_interval(secs => v_anti_snipe_s)) AT TIME ZONE 'UTC',
                                     'YYYY-MM-DD"T"HH24:MI:SS"Z"')
                    ELSE to_char(v_end_time AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
                END
            ),
           last_activity_at = NOW()
     WHERE id = p_thread_id;

    -- Item 7: previous bidder was captured BEFORE the type_data update.
    IF v_previous_bidder IS NOT NULL AND v_previous_bidder <> p_bidder_id THEN
        INSERT INTO forum.notifications (
            recipient_id, kind, actor_id, target_kind, target_id
        )
        VALUES (
            v_previous_bidder, 'auction_outbid', p_bidder_id, 'thread', p_thread_id
        );
    END IF;

    RETURN v_bid_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_place_bid(UUID, TEXT, BIGINT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_place_bid(UUID, TEXT, BIGINT, TEXT)
    TO service_role;

NOTIFY pgrst, 'reload schema';

-- migrate:down

CREATE OR REPLACE FUNCTION forum.service_place_bid(
    p_bidder_id UUID,
    p_thread_id TEXT,
    p_amount    BIGINT,
    p_currency  TEXT
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_bid_id           TEXT;
    v_current_bid      BIGINT;
    v_previous_bidder  UUID;
    v_min_increment    BIGINT;
    v_end_time         TIMESTAMPTZ;
    v_type             forum.thread_type;
    v_anti_snipe       BOOLEAN;
    v_anti_snipe_s     INTEGER;
    v_currency         TEXT;
    v_reserve          BIGINT;
    v_normalized_curr  TEXT;
BEGIN
    IF forum.is_user_banned(p_bidder_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    IF p_amount IS NULL OR p_amount <= 0 THEN
        RAISE EXCEPTION 'bid amount must be positive';
    END IF;
    IF p_currency IS NULL
       OR length(trim(p_currency)) < 2
       OR length(trim(p_currency)) > 16 THEN
        RAISE EXCEPTION 'invalid currency';
    END IF;

    -- Self-bidding lets the owner inflate their own auction.
    IF EXISTS (
        SELECT 1 FROM forum.threads
         WHERE id = p_thread_id AND author_id = p_bidder_id
    ) THEN
        RAISE EXCEPTION 'cannot bid on own auction';
    END IF;

    v_normalized_curr := lower(trim(p_currency));

    SELECT thread_type,
           (type_data->>'current_bid')::BIGINT,
           (type_data->>'current_bidder_id')::UUID,
           COALESCE((type_data->>'min_increment')::BIGINT, 1),
           (type_data->>'end_time')::TIMESTAMPTZ,
           COALESCE((type_data->>'anti_snipe_enabled')::BOOLEAN, FALSE),
           COALESCE((type_data->>'anti_snipe_extend_seconds')::INTEGER, 0),
           lower(trim(type_data->>'currency')),
           NULLIF(type_data->>'reserve_price','')::BIGINT
      INTO v_type, v_current_bid, v_previous_bidder,
           v_min_increment, v_end_time, v_anti_snipe, v_anti_snipe_s,
           v_currency, v_reserve
      FROM forum.threads
     WHERE id = p_thread_id
         FOR UPDATE;

    IF v_type IS NULL THEN
        RAISE EXCEPTION 'thread % not found', p_thread_id;
    END IF;
    IF v_type <> 'auction' THEN
        RAISE EXCEPTION 'thread % is not an auction (type = %)', p_thread_id, v_type;
    END IF;
    IF v_end_time IS NOT NULL AND v_end_time < NOW() THEN
        RAISE EXCEPTION 'auction % has ended at %', p_thread_id, v_end_time;
    END IF;
    -- Currency must match the auction's declared currency. Bidding in
    -- a different denomination would corrupt current_bid comparisons.
    IF v_currency IS NOT NULL AND v_currency <> v_normalized_curr THEN
        RAISE EXCEPTION 'bid currency % does not match auction currency %',
            v_normalized_curr, v_currency;
    END IF;
    IF p_amount < COALESCE(v_current_bid, 0) + v_min_increment THEN
        RAISE EXCEPTION 'bid % below minimum (current %, increment %)', p_amount, v_current_bid, v_min_increment;
    END IF;
    -- Reserve check: first bid that meets reserve clears it; later
    -- bids only need to top current_bid + increment.
    IF v_reserve IS NOT NULL
       AND v_current_bid IS NULL
       AND p_amount < v_reserve THEN
        RAISE EXCEPTION 'bid % below reserve %', p_amount, v_reserve;
    END IF;

    INSERT INTO forum.auction_bids (thread_id, bidder_id, amount, currency)
         VALUES (p_thread_id, p_bidder_id, p_amount, v_normalized_curr)
      RETURNING id INTO v_bid_id;

    UPDATE forum.threads
       SET type_data = type_data
            || jsonb_build_object(
                'current_bid', p_amount,
                'current_bidder_id', p_bidder_id::TEXT,
                'bid_count', COALESCE((type_data->>'bid_count')::INTEGER, 0) + 1,
                'end_time', CASE
                    WHEN v_anti_snipe AND v_end_time - NOW() < make_interval(secs => v_anti_snipe_s)
                        THEN (NOW() + make_interval(secs => v_anti_snipe_s))::TEXT
                    ELSE v_end_time::TEXT
                END
            ),
           last_activity_at = NOW()
     WHERE id = p_thread_id;

    -- Item 7: previous bidder was captured BEFORE the type_data update.
    IF v_previous_bidder IS NOT NULL AND v_previous_bidder <> p_bidder_id THEN
        INSERT INTO forum.notifications (
            recipient_id, kind, actor_id, target_kind, target_id
        )
        VALUES (
            v_previous_bidder, 'auction_outbid', p_bidder_id, 'thread', p_thread_id
        );
    END IF;

    RETURN v_bid_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_place_bid(UUID, TEXT, BIGINT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_place_bid(UUID, TEXT, BIGINT, TEXT)
    TO service_role;

NOTIFY pgrst, 'reload schema';
