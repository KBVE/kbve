-- Companion test fixtures for 20261218042030_discordsh_ad_booking.
-- Run via: ./test-migration.sh 20261218042030_discordsh_ad_booking
--
-- Booking pays once per key, never sells a place twice, keeps every
-- per-account and per-listing limit, and refuses listings that may not
-- advertise; cancelling refunds once and only before the cutoff.

-- SEED

DELETE FROM discordsh.ad_bookings
 WHERE listing_id IN ('941370000000000011', '941370000000000012', '941370000000000013',
                      '941370000000000014', '941370000000000015', '941370000000000016');
DELETE FROM discordsh.listings
 WHERE listing_id IN ('941370000000000011', '941370000000000012', '941370000000000013',
                      '941370000000000014', '941370000000000015', '941370000000000016');

INSERT INTO auth.users (id) VALUES
    ('da137000-0000-4000-8000-000000000011'),
    ('da137000-0000-4000-8000-000000000012'),
    ('da137000-0000-4000-8000-000000000013')
ON CONFLICT (id) DO NOTHING;

-- 11, 12: A's live servers; 13: B's; 14: A's NSFW; 15: A's pending bot; 16: C's, who has no credits.
INSERT INTO discordsh.listings (listing_id, kind, owner_id, name, summary, categories, status) VALUES
    ('941370000000000011', 'server', 'da137000-0000-4000-8000-000000000011', 'A one', 'Ads', '{1,2}', 1),
    ('941370000000000012', 'server', 'da137000-0000-4000-8000-000000000011', 'A two', 'Ads', '{1}', 1),
    ('941370000000000013', 'server', 'da137000-0000-4000-8000-000000000012', 'B one', 'Ads', '{1}', 1),
    ('941370000000000014', 'server', 'da137000-0000-4000-8000-000000000011', 'A nsfw', 'Ads', '{1,12}', 1),
    ('941370000000000015', 'bot',    'da137000-0000-4000-8000-000000000011', 'A bot', 'Ads', '{1}', 2),
    ('941370000000000016', 'server', 'da137000-0000-4000-8000-000000000013', 'C one', 'Ads', '{1}', 1);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_a     UUID := 'da137000-0000-4000-8000-000000000011';
    v_b     UUID := 'da137000-0000-4000-8000-000000000012';
    v_c     UUID := 'da137000-0000-4000-8000-000000000013';
    v_this  DATE := discordsh.ad_this_week();
    v_w2    DATE := discordsh.ad_this_week() + 14;
    v_key   UUID := gen_random_uuid();
    v_acct  UUID := wallet.ensure_user_account('da137000-0000-4000-8000-000000000011');
    v_bal   BIGINT;
    v_start BIGINT;
    v_r     RECORD;
    v_r2    RECORD;
    v_n     INTEGER;
    v_id    TEXT;
BEGIN
    PERFORM wallet.service_credit(v_acct, 'credits', 10000, 'admin', 'ad test', NULL, NULL, gen_random_uuid());
    PERFORM wallet.service_credit(wallet.ensure_user_account(v_b), 'credits', 10000, 'admin', 'ad test', NULL, NULL, gen_random_uuid());
    SELECT credits INTO v_start FROM wallet.balance WHERE account_id = v_acct;

    -- Nothing is on sale while every slot is inactive.
    IF EXISTS (SELECT 1 FROM discordsh.service_ad_calendar()) THEN
        RAISE EXCEPTION 'fail: the calendar showed an inactive slot';
    END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_w2, 1, 'Join us', 'A friendly server', v_key);
    IF v_r.success THEN RAISE EXCEPTION 'fail: an inactive slot sold'; END IF;

    UPDATE discordsh.ad_slots SET active = true
     WHERE surface IN ('home', 'servers', 'bots') OR category IN (1, 2);

    SELECT count(*) INTO v_n FROM discordsh.service_ad_calendar('category', 1::SMALLINT);
    IF v_n <> 8 THEN RAISE EXCEPTION 'fail: calendar showed % weeks, expected 8', v_n; END IF;
    IF (SELECT min(week) FROM discordsh.service_ad_calendar('home')) <> v_this + 7 THEN
        RAISE EXCEPTION 'fail: the calendar does not start next week';
    END IF;

    -- Shape and listing refusals.
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_w2 + 1, 1, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: a Tuesday was booked'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_this, 1, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: the running week was booked'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_this + 56, 2, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: a week past eight ahead was booked'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_w2, 5, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: five weeks were booked'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_w2, 1, repeat('x', 61), 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: a 61-character headline was taken'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000013', 'category', 1::SMALLINT, v_w2, 1, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: someone else''s listing was advertised'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000014', 'category', 1::SMALLINT, v_w2, 1, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: an NSFW listing was advertised'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000015', 'bots', NULL, v_w2, 1, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: a listing not live was advertised'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'bots', NULL, v_w2, 1, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: a server was advertised on /bots/'; END IF;
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000012', 'category', 2::SMALLINT, v_w2, 1, 'h', 'b');
    IF v_r.success THEN RAISE EXCEPTION 'fail: a listing was advertised outside its category'; END IF;
    IF EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE buyer_id = v_a) THEN
        RAISE EXCEPTION 'fail: a refused booking left a row';
    END IF;

    -- Not enough credits charges nothing and holds nothing.
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_c, '941370000000000016', 'category', 1::SMALLINT, v_w2, 1, 'h', 'b');
    IF v_r.success OR v_r.message NOT LIKE 'Not enough credits%' THEN
        RAISE EXCEPTION 'fail: a booking without credits: %', v_r.message;
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE buyer_id = v_c) THEN
        RAISE EXCEPTION 'fail: an unpaid booking left a row';
    END IF;

    -- A booking pays once, and a retry answers with it.
    SELECT * INTO v_r FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_w2, 1, ' Join us ', 'A friendly server', v_key);
    IF NOT v_r.success OR v_r.credits_paid <> 300 THEN
        RAISE EXCEPTION 'fail: first booking: %', v_r.message;
    END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 1::SMALLINT, v_w2, 1, 'Join us', 'A friendly server', v_key);
    IF NOT v_r2.success OR v_r2.booking_id <> v_r.booking_id THEN
        RAISE EXCEPTION 'fail: a retry did not answer with its booking';
    END IF;
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_acct;
    IF v_bal <> v_start - 300 THEN RAISE EXCEPTION 'fail: balance % after one booking and a retry', v_bal; END IF;
    IF (SELECT headline FROM discordsh.ad_bookings WHERE booking_id = v_r.booking_id) <> 'Join us' THEN
        RAISE EXCEPTION 'fail: the headline was not trimmed';
    END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_a, '941370000000000012', 'category', 1::SMALLINT, v_w2 + 7, 1, 'h', 'b', v_key);
    IF v_r2.success THEN RAISE EXCEPTION 'fail: a key was reused for another booking'; END IF;

    -- The last place in a week sells once.
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_b, '941370000000000013', 'category', 1::SMALLINT, v_w2, 1, 'h', 'b');
    IF v_r2.success OR v_r2.message NOT LIKE '%sold out%' THEN
        RAISE EXCEPTION 'fail: the last place sold twice: %', v_r2.message;
    END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_b, '941370000000000013', 'category', 1::SMALLINT, v_w2 - 7, 2, 'h', 'b');
    IF v_r2.success THEN RAISE EXCEPTION 'fail: a range over a sold-out week sold'; END IF;
    IF EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE buyer_id = v_b) THEN
        RAISE EXCEPTION 'fail: a sold-out booking left a row';
    END IF;

    -- One running ad per surface, per account: category 2 overlaps category 1.
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_a, '941370000000000011', 'category', 2::SMALLINT, v_w2, 1, 'h', 'b');
    IF v_r2.success THEN RAISE EXCEPTION 'fail: two ads on one surface in one week'; END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_a, '941370000000000012', 'category', 1::SMALLINT, v_w2 + 7, 1, 'h', 'b');
    IF NOT v_r2.success THEN RAISE EXCEPTION 'fail: a later week on the surface was refused: %', v_r2.message; END IF;

    -- Overlapping multi-week bookings share the home rail's places.
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_b, '941370000000000013', 'home', NULL, v_w2, 2, 'h', 'b');
    IF NOT v_r2.success THEN RAISE EXCEPTION 'fail: B''s home booking: %', v_r2.message; END IF;

    -- Four weeks ahead per account: A holds 2, so 3 more is refused and 2 fits.
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_a, '941370000000000011', 'home', NULL, v_w2 - 7, 3, 'h', 'b');
    IF v_r2.success THEN RAISE EXCEPTION 'fail: an account held five weeks'; END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_a, '941370000000000011', 'home', NULL, v_w2 - 7, 2, 'h', 'b');
    IF NOT v_r2.success THEN RAISE EXCEPTION 'fail: A''s home booking: %', v_r2.message; END IF;
    IF (SELECT place FROM discordsh.ad_booking_weeks WHERE booking_id = v_r2.booking_id AND week = v_w2) <> 2 THEN
        RAISE EXCEPTION 'fail: the overlapping week did not take the next place';
    END IF;

    -- Per listing: the listing keeps its limits when it changes hands.
    UPDATE discordsh.listings SET owner_id = v_b WHERE listing_id = '941370000000000011';
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_b, '941370000000000011', 'servers', NULL, v_w2 + 14, 2, 'h', 'b');
    IF v_r2.success THEN RAISE EXCEPTION 'fail: a listing held five weeks'; END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_b, '941370000000000011', 'category', 2::SMALLINT, v_w2, 1, 'h', 'b');
    IF v_r2.success THEN RAISE EXCEPTION 'fail: one listing ran two ads on a surface in a week across accounts'; END IF;
    UPDATE discordsh.listings SET owner_id = v_a WHERE listing_id = '941370000000000011';

    -- Cancel refunds once, frees the place, and a retry does not refund again.
    SELECT * INTO v_r2 FROM discordsh.service_ad_cancel(v_b, v_r.booking_id);
    IF v_r2.success THEN RAISE EXCEPTION 'fail: someone else cancelled a booking'; END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_cancel(v_a, v_r.booking_id);
    IF NOT v_r2.success OR v_r2.refunded <> 300 THEN RAISE EXCEPTION 'fail: cancel: %', v_r2.message; END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_cancel(v_a, v_r.booking_id);
    IF NOT v_r2.success THEN RAISE EXCEPTION 'fail: a retried cancel failed'; END IF;
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_acct;
    IF v_bal <> v_start - 300 - 4000 THEN RAISE EXCEPTION 'fail: balance % after cancel and retry', v_bal; END IF;
    SELECT * INTO v_r2 FROM discordsh.service_ad_book(v_b, '941370000000000013', 'category', 1::SMALLINT, v_w2, 1, 'h', 'b');
    IF NOT v_r2.success THEN RAISE EXCEPTION 'fail: a cancelled place did not free: %', v_r2.message; END IF;

    -- Inside 48 hours of the start, a booking stays.
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid)
    SELECT slot_id, '941370000000000012', v_a, v_this, v_this, 'h', 'b', 300
      FROM discordsh.ad_slots WHERE category = 2
    RETURNING booking_id INTO v_id;
    SELECT * INTO v_r FROM discordsh.service_ad_cancel(v_a, v_id);
    IF v_r.success THEN RAISE EXCEPTION 'fail: a running booking was cancelled'; END IF;

    DELETE FROM discordsh.ad_bookings WHERE buyer_id IN (v_a, v_b, v_c);
    UPDATE discordsh.ad_slots SET active = false;
END;
$$;

DO $$
BEGIN
    IF has_function_privilege('authenticated',
           'discordsh.service_ad_book(UUID, TEXT, TEXT, SMALLINT, DATE, INTEGER, TEXT, TEXT, UUID)', 'EXECUTE')
       OR has_function_privilege('anon', 'discordsh.service_ad_cancel(UUID, TEXT)', 'EXECUTE')
       OR has_function_privilege('anon', 'discordsh.service_ad_calendar(TEXT, SMALLINT)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: an ad function is callable by a client role';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('discordsh.service_ad_book(UUID, TEXT, TEXT, SMALLINT, DATE, INTEGER, TEXT, TEXT, UUID)') IS NOT NULL
       OR to_regprocedure('discordsh.service_ad_cancel(UUID, TEXT)') IS NOT NULL
       OR to_regprocedure('discordsh.service_ad_calendar(TEXT, SMALLINT)') IS NOT NULL
       OR to_regprocedure('discordsh.ad_lock(SMALLINT, DATE)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: an ad booking function survived rollback';
    END IF;
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'discordsh' AND table_name = 'ad_bookings'
                  AND column_name = 'request_key') THEN
        RAISE EXCEPTION 'fail: request_key survived rollback';
    END IF;
END;
$$;

DELETE FROM discordsh.listings
 WHERE listing_id IN ('941370000000000011', '941370000000000012', '941370000000000013',
                      '941370000000000014', '941370000000000015', '941370000000000016');
