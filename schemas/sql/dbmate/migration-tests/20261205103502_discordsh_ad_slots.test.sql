-- Companion test fixtures for 20261205103502_discordsh_ad_slots.
-- Run via: ./test-migration.sh 20261205103502_discordsh_ad_slots
--
-- After up every slot exists and none is active, no slot sells into NSFW, a
-- booking runs one to four whole weeks, and a slot sells no more places in a
-- week than its capacity. After down the tables are gone.

-- SEED

DELETE FROM discordsh.listings WHERE listing_id = '941370000000000001';

INSERT INTO auth.users (id) VALUES ('da137000-0000-4000-8000-000000000001')
ON CONFLICT (id) DO NOTHING;

SELECT * FROM discordsh.service_submit_server(
    'da137000-0000-4000-8000-000000000001', '941370000000000001',
    'Ad Guild', 'A server that buys ads', 'adguild');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_user  UUID := 'da137000-0000-4000-8000-000000000001';
    v_lid   TEXT := '941370000000000001';
    v_mon   DATE := date_trunc('week', NOW())::DATE + 7;
    v_home  SMALLINT;
    v_cat   SMALLINT;
    v_b     TEXT[] := '{}';
    v_id    TEXT;
    i       INTEGER;
BEGIN
    IF (SELECT count(*) FROM discordsh.ad_slots) <> 14 THEN
        RAISE EXCEPTION 'fail: expected 14 slots, got %', (SELECT count(*) FROM discordsh.ad_slots);
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.ad_slots WHERE active) THEN
        RAISE EXCEPTION 'fail: a slot is active';
    END IF;
    SELECT slot_id INTO v_home FROM discordsh.ad_slots WHERE surface = 'home' AND capacity = 3;
    SELECT slot_id INTO v_cat FROM discordsh.ad_slots WHERE surface = 'category' AND category = 1;
    IF v_home IS NULL OR v_cat IS NULL THEN
        RAISE EXCEPTION 'fail: home or category 1 slot missing';
    END IF;

    BEGIN
        INSERT INTO discordsh.ad_slots (surface, category, capacity, price_per_week)
        VALUES ('category', 12, 1, 300);
        RAISE EXCEPTION 'fail: an NSFW category slot was made';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO discordsh.ad_slots (surface, category, capacity, price_per_week)
        VALUES ('servers', NULL, 1, 1000);
        RAISE EXCEPTION 'fail: a second servers slot was made';
    EXCEPTION WHEN unique_violation THEN NULL;
    END;

    -- Weeks: Mondays only, last not before first, at most four.
    BEGIN
        INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid)
        VALUES (v_cat, v_lid, v_user, v_mon + 7, v_mon, 'h', 'b', 300);
        RAISE EXCEPTION 'fail: last week before first was booked';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid)
        VALUES (v_cat, v_lid, v_user, v_mon + 1, v_mon + 1, 'h', 'b', 300);
        RAISE EXCEPTION 'fail: a Tuesday was booked';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid)
        VALUES (v_cat, v_lid, v_user, v_mon, v_mon + 28, 'h', 'b', 1500);
        RAISE EXCEPTION 'fail: five weeks were booked';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid)
        VALUES (v_cat, v_lid, v_user, v_mon, v_mon, repeat('x', 61), 'b', 300);
        RAISE EXCEPTION 'fail: a 61-character headline was taken';
    EXCEPTION WHEN check_violation THEN NULL;
    END;

    -- Capacity: the home rail's three places fill, a fourth fails.
    FOR i IN 1..4 LOOP
        INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid)
        VALUES (v_home, v_lid, v_user, v_mon, v_mon, 'Join us', 'A friendly server', 2000)
        RETURNING booking_id INTO v_id;
        v_b := v_b || v_id;
    END LOOP;
    FOR i IN 1..3 LOOP
        INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
        VALUES (v_home, v_mon, i, v_b[i]);
    END LOOP;
    BEGIN
        INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
        VALUES (v_home, v_mon, 4, v_b[4]);
        RAISE EXCEPTION 'fail: a fourth place sold on a three-place slot';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
        VALUES (v_home, v_mon, 1, v_b[4]);
        RAISE EXCEPTION 'fail: a taken place sold twice';
    EXCEPTION WHEN unique_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
        VALUES (v_home, v_mon + 7, 1, v_b[4]);
        RAISE EXCEPTION 'fail: a week outside the booking was held';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
        VALUES (v_cat, v_mon, 1, v_b[4]);
        RAISE EXCEPTION 'fail: a booking held a place on another slot';
    EXCEPTION WHEN foreign_key_violation THEN NULL;
    END;

    -- A booking gone frees its place.
    DELETE FROM discordsh.ad_bookings WHERE booking_id = v_b[1];
    INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
    VALUES (v_home, v_mon, 1, v_b[4]);

    DELETE FROM discordsh.ad_bookings WHERE booking_id = ANY (v_b);
    IF EXISTS (SELECT 1 FROM discordsh.ad_booking_weeks) THEN
        RAISE EXCEPTION 'fail: weeks outlived their bookings';
    END IF;
END;
$$;

DO $$
BEGIN
    IF has_table_privilege('anon', 'discordsh.ad_bookings', 'SELECT')
       OR has_table_privilege('authenticated', 'discordsh.ad_slots', 'SELECT') THEN
        RAISE EXCEPTION 'fail: an ad table is readable by a client role';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('discordsh.ad_slots') IS NOT NULL
       OR to_regclass('discordsh.ad_bookings') IS NOT NULL
       OR to_regclass('discordsh.ad_booking_weeks') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: ad tables survived rollback';
    END IF;
    IF to_regprocedure('discordsh.trg_ad_booking_week_fits()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the week trigger function survived rollback';
    END IF;
END;
$$;

DELETE FROM discordsh.listings WHERE listing_id = '941370000000000001';
