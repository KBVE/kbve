-- Companion test fixtures for 20261219011928_discordsh_ad_staff.
-- Run via: ./test-migration.sh 20261219011928_discordsh_ad_staff
--
-- Staff see the queue and take ads down, refunded unless for a breach; the
-- sweep starts, ends, expires and takes down what it should, once; a deleted
-- listing refunds its ads and keeps their record, unless it goes in a cascade.

-- SEED

DELETE FROM discordsh.ad_bookings WHERE buyer_id IN
    ('da395000-0000-4000-8000-000000000041', 'da395000-0000-4000-8000-000000000042',
     'da395000-0000-4000-8000-000000000044');
DELETE FROM discordsh.listings WHERE listing_id IN
    ('941395000000000041', '941395000000000042', '941395000000000043', '941395000000000044', '941395000000000045',
     '941395000000000046', '941395000000000047', '941395000000000048');
INSERT INTO auth.users (id) VALUES
    ('da395000-0000-4000-8000-000000000041'),
    ('da395000-0000-4000-8000-000000000042'),
    ('da395000-0000-4000-8000-000000000043'),
    ('da395000-0000-4000-8000-000000000044')
ON CONFLICT (id) DO NOTHING;
INSERT INTO staff.members (user_id, permissions)
VALUES ('da395000-0000-4000-8000-000000000043', 2)
ON CONFLICT (user_id) DO UPDATE SET permissions = 2;
INSERT INTO discordsh.listings (listing_id, kind, owner_id, name, summary, categories, status) VALUES
    ('941395000000000041', 'server', 'da395000-0000-4000-8000-000000000041', 'A one', 'Ads', '{1}', 1),
    ('941395000000000042', 'server', 'da395000-0000-4000-8000-000000000042', 'B one', 'Ads', '{1}', 1),
    ('941395000000000043', 'server', 'da395000-0000-4000-8000-000000000041', 'A two', 'Ads', '{1}', 1),
    ('941395000000000044', 'server', 'da395000-0000-4000-8000-000000000044', 'D one', 'Ads', '{1}', 1),
    ('941395000000000045', 'server', 'da395000-0000-4000-8000-000000000042', 'B two', 'Ads', '{1}', 1),
    ('941395000000000046', 'server', 'da395000-0000-4000-8000-000000000041', 'A three', 'Ads', '{1}', 4),
    ('941395000000000047', 'server', 'da395000-0000-4000-8000-000000000041', 'A four', 'Ads', '{1}', 1),
    ('941395000000000048', 'server', 'da395000-0000-4000-8000-000000000042', 'B three', 'Ads', '{1}', 1);

-- ASSERT_AFTER_UP

-- A delete from another trigger stands in for a deleted user's cascade.
CREATE TEMP TABLE cascade_from (listing_id TEXT);
CREATE FUNCTION pg_temp.cascade_delete() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM discordsh.listings WHERE listing_id = OLD.listing_id;
    RETURN OLD;
END;
$$;
CREATE TRIGGER cascade_delete AFTER DELETE ON cascade_from
    FOR EACH ROW EXECUTE FUNCTION pg_temp.cascade_delete();

DO $$
DECLARE
    v_a     UUID := 'da395000-0000-4000-8000-000000000041';
    v_b     UUID := 'da395000-0000-4000-8000-000000000042';
    v_staff UUID := 'da395000-0000-4000-8000-000000000043';
    v_d     UUID := 'da395000-0000-4000-8000-000000000044';
    v_acct  UUID := wallet.ensure_user_account('da395000-0000-4000-8000-000000000041');
    v_this  DATE := discordsh.ad_this_week();
    v_slot  SMALLINT;
    v_start BIGINT;
    v_bal   BIGINT;
    v_id    TEXT;
    v_old   TEXT;
    v_run   TEXT;
    v_ban   TEXT;
    v_hid   TEXT;
    v_late  TEXT;
    v_pend  TEXT;
    v_appr  TEXT;
    v_gone  TEXT;
    v_n     BIGINT;
    v_row   discordsh.ad_bookings%ROWTYPE;
    v_bacct UUID := wallet.ensure_user_account('da395000-0000-4000-8000-000000000042');
    v_end   TIMESTAMPTZ := (discordsh.ad_this_week() + 7)::TIMESTAMP AT TIME ZONE 'UTC';
    v_week1 BIGINT;
    v_week2 BIGINT;
    v_cat   TEXT;
    v_bstart BIGINT;
    r       RECORD;
BEGIN
    PERFORM wallet.service_credit(v_acct, 'credits', 5000, 'admin', 'ad test', NULL, NULL, gen_random_uuid());
    SELECT credits INTO v_start FROM wallet.balance WHERE account_id = v_acct;
    UPDATE discordsh.ad_slots SET active = true WHERE category = 1;
    SELECT slot_id INTO v_slot FROM discordsh.ad_slots WHERE category = 1;

    SELECT * INTO r FROM discordsh.service_ad_book(v_a, '941395000000000041', 'category', 1::SMALLINT, v_this + 14, 2, 'h', 'b');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: booking: %', r.message; END IF;
    v_id := r.booking_id;

    -- The queue is staff's, and shows the booking with its listing.
    BEGIN
        PERFORM * FROM discordsh.service_staff_ad_queue(v_a);
        RAISE EXCEPTION 'fail: a buyer read the queue';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    SELECT * INTO r FROM discordsh.service_staff_ad_queue(v_staff) q WHERE q.booking_id = v_id;
    IF NOT FOUND OR r.listing_name <> 'A one' OR NOT r.listing_ok OR r.credits_paid <> 600 THEN
        RAISE EXCEPTION 'fail: the queue row: %', r;
    END IF;

    -- Takedown: staff only, with a reason and a breach flag, approved ads only.
    SELECT * INTO r FROM discordsh.service_staff_ad_takedown(v_staff, v_id, 'Off policy', false);
    IF r.success THEN RAISE EXCEPTION 'fail: a pending ad was taken down'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, true);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: approve: %', r; END IF;
    IF EXISTS (SELECT 1 FROM discordsh.service_staff_ad_queue(v_staff) q WHERE q.booking_id = v_id) THEN
        RAISE EXCEPTION 'fail: an approved ad stayed in the queue';
    END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_takedown(v_a, v_id, 'Off policy', false);
    IF r.success THEN RAISE EXCEPTION 'fail: the buyer took an ad down'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_takedown(v_staff, v_id, ' ', false);
    IF r.success THEN RAISE EXCEPTION 'fail: a takedown without a reason'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_takedown(v_staff, v_id, 'Off policy', NULL);
    IF r.success THEN RAISE EXCEPTION 'fail: a takedown without a breach answer'; END IF;

    -- Not the buyer's fault and not started: all of it back, once.
    SELECT * INTO r FROM discordsh.service_staff_ad_takedown(v_staff, v_id, 'Staff mistake', false);
    IF NOT r.success OR r.refunded <> 600 THEN RAISE EXCEPTION 'fail: takedown: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_takedown(v_staff, v_id, 'Staff mistake', false);
    IF NOT r.success OR r.refunded <> 0 THEN RAISE EXCEPTION 'fail: a retried takedown: %', r; END IF;
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_acct;
    IF v_bal <> v_start THEN RAISE EXCEPTION 'fail: balance % after a takedown, expected %', v_bal, v_start; END IF;
    IF EXISTS (SELECT 1 FROM discordsh.ad_booking_weeks WHERE booking_id = v_id) THEN
        RAISE EXCEPTION 'fail: a taken-down ad holds its weeks';
    END IF;
    IF (SELECT count(*) FROM discordsh.moderation_log
         WHERE action = 'ad' AND detail->>'booking_id' = v_id AND detail->>'op' = 'takedown') <> 1 THEN
        RAISE EXCEPTION 'fail: one takedown is not one log row';
    END IF;

    -- A breach is not refunded; time left is refunded by the second.
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb,
                                       credits_paid, status, started_at)
    VALUES (v_slot, '941395000000000041', v_a, v_this, v_this, 'h', 'b', 300, 'approved', NOW())
    RETURNING booking_id INTO v_run;
    SELECT * INTO r FROM discordsh.service_staff_ad_takedown(v_staff, v_run, 'Phishing', true);
    IF NOT r.success OR r.refunded <> 0 THEN RAISE EXCEPTION 'fail: a breach was refunded: %', r; END IF;
    SELECT * INTO v_row FROM discordsh.ad_bookings WHERE booking_id = v_run;
    v_row.first_week := v_this - 7;
    v_row.credits_paid := 600;
    -- The time left of this week, as a share of what one or two weeks cost.
    v_week1 := floor(300 * extract(epoch FROM v_end - NOW()) / extract(epoch FROM INTERVAL '7 days'))::BIGINT;
    v_week2 := floor(600 * extract(epoch FROM v_end - NOW()) / extract(epoch FROM INTERVAL '14 days'))::BIGINT;
    IF v_week1 NOT BETWEEN 1 AND 299 THEN RAISE EXCEPTION 'fail: the test clock is at a week edge'; END IF;
    v_n := discordsh.ad_unused(v_row);
    IF v_n <> v_week2 THEN RAISE EXCEPTION 'fail: unused % of a half-run ad, expected %', v_n, v_week2; END IF;
    v_row.first_week := v_this + 7;
    v_row.last_week := v_this + 7;
    IF discordsh.ad_unused(v_row) <> 600 THEN
        RAISE EXCEPTION 'fail: an ad not started is not unused in full';
    END IF;

    -- The sweep.
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid, status)
    VALUES (v_slot, '941395000000000041', v_a, v_this - 7, v_this - 7, 'h', 'b', 300, 'pending')
    RETURNING booking_id INTO v_late;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid, status)
    VALUES (v_slot, '941395000000000041', v_a, v_this, v_this + 7, 'h', 'b', 600, 'approved')
    RETURNING booking_id INTO v_run;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb,
                                       credits_paid, status, started_at)
    VALUES (v_slot, '941395000000000043', v_a, v_this - 14, v_this - 7, 'h', 'b', 600, 'approved', NOW() - INTERVAL '10 days')
    RETURNING booking_id INTO v_old;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb,
                                       credits_paid, status, started_at)
    VALUES (v_slot, '941395000000000042', v_b, v_this, v_this, 'h', 'b', 300, 'approved', NOW())
    RETURNING booking_id INTO v_ban;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid, status)
    VALUES (v_slot, '941395000000000045', v_b, v_this, v_this, 'h', 'b', 300, 'approved')
    RETURNING booking_id INTO v_hid;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb,
                                       credits_paid, status, started_at)
    VALUES (v_slot, '941395000000000048', v_b, v_this, v_this, 'h', 'b', 300, 'approved', NOW())
    RETURNING booking_id INTO v_cat;
    INSERT INTO discordsh.ad_booking_weeks (slot_id, week, place, booking_id)
    SELECT v_slot, v_this - 14 + 7 * i, 1, v_old FROM generate_series(0, 1) AS i
    ON CONFLICT DO NOTHING;
    UPDATE discordsh.listings SET categories = '{2}' WHERE listing_id = '941395000000000048';
    SELECT credits INTO v_bstart FROM wallet.balance WHERE account_id = v_bacct;
    UPDATE discordsh.listings SET status = 4 WHERE listing_id = '941395000000000042';
    UPDATE discordsh.listings SET status = 3 WHERE listing_id = '941395000000000045';

    SELECT * INTO r FROM discordsh.service_ad_sweep();
    IF r.started < 1 OR r.ended < 1 OR r.refunded < 3 THEN RAISE EXCEPTION 'fail: sweep counts %', r; END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_late AND status = 'rejected') THEN
        RAISE EXCEPTION 'fail: an unreviewed ad past its start was not refunded';
    END IF;
    IF (SELECT (detail->>'refund')::BIGINT FROM discordsh.moderation_log
         WHERE detail->>'booking_id' = v_late AND detail->>'op' = 'expire') <> 300 THEN
        RAISE EXCEPTION 'fail: an expired ad was not refunded in full';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings
                    WHERE booking_id = v_run AND status = 'approved' AND started_at IS NOT NULL) THEN
        RAISE EXCEPTION 'fail: an approved ad in its week did not start';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_old AND status = 'ended')
       OR EXISTS (SELECT 1 FROM discordsh.ad_booking_weeks WHERE booking_id = v_old) THEN
        RAISE EXCEPTION 'fail: an ad past its last week did not end and let go of its weeks';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_cat AND status = 'taken_down')
       OR (SELECT (detail->>'refund')::BIGINT FROM discordsh.moderation_log
            WHERE detail->>'booking_id' = v_cat AND detail->>'op' = 'takedown') <> v_week1 THEN
        RAISE EXCEPTION 'fail: an ad whose listing left its category was not taken down for the time left';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_ban AND status = 'taken_down')
       OR (SELECT (detail->>'refund')::BIGINT FROM discordsh.moderation_log
            WHERE detail->>'booking_id' = v_ban AND detail->>'op' = 'takedown') <> 0 THEN
        RAISE EXCEPTION 'fail: a banned listing''s ad was not taken down unrefunded';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_hid AND status = 'taken_down')
       OR (SELECT (detail->>'refund')::BIGINT FROM discordsh.moderation_log
            WHERE detail->>'booking_id' = v_hid AND detail->>'op' = 'takedown') <> v_week1 THEN
        RAISE EXCEPTION 'fail: a hidden listing''s ad was not refunded for the time left';
    END IF;
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_bacct;
    IF v_bal <> v_bstart + 2 * v_week1 THEN
        RAISE EXCEPTION 'fail: B''s balance % after two takedowns, expected %', v_bal, v_bstart + 2 * v_week1;
    END IF;
    SELECT started_at INTO r FROM discordsh.ad_bookings WHERE booking_id = v_run;
    PERFORM discordsh.service_ad_sweep();
    IF (SELECT started_at FROM discordsh.ad_bookings WHERE booking_id = v_run) IS DISTINCT FROM r.started_at
       OR (SELECT count(*) FROM discordsh.moderation_log WHERE detail->>'booking_id' IN (v_late, v_ban, v_hid, v_cat)) <> 4 THEN
        RAISE EXCEPTION 'fail: a second sweep did the work again';
    END IF;

    -- A deleted listing refunds its ads and keeps their record.
    SELECT * INTO r FROM discordsh.service_ad_book(v_a, '941395000000000043', 'category', 1::SMALLINT, v_this + 28, 1, 'h', 'b');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: booking two: %', r.message; END IF;
    v_pend := r.booking_id;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid, status)
    VALUES (v_slot, '941395000000000043', v_a, v_this + 42, v_this + 42, 'h', 'b', 300, 'approved')
    RETURNING booking_id INTO v_appr;
    SELECT credits INTO v_start FROM wallet.balance WHERE account_id = v_acct;
    DELETE FROM discordsh.listings WHERE listing_id = '941395000000000043';
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_pend AND status = 'rejected' AND listing_id IS NULL)
       OR NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_appr AND status = 'taken_down' AND listing_id IS NULL)
       OR NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_old AND status = 'ended' AND listing_id IS NULL) THEN
        RAISE EXCEPTION 'fail: a deleted listing''s ads were not closed and kept';
    END IF;
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_acct;
    IF v_bal <> v_start + 600 THEN RAISE EXCEPTION 'fail: balance % after a listing went, expected %', v_bal, v_start + 600; END IF;

    -- A running ad's deleted listing refunds the time left, a banned one's nothing.
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb,
                                       credits_paid, status, started_at)
    VALUES (v_slot, '941395000000000047', v_a, v_this, v_this, 'h', 'b', 300, 'approved', NOW())
    RETURNING booking_id INTO v_appr;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb,
                                       credits_paid, status, started_at)
    VALUES (v_slot, '941395000000000046', v_a, v_this, v_this, 'h', 'b', 300, 'approved', NOW())
    RETURNING booking_id INTO v_pend;
    DELETE FROM discordsh.listings WHERE listing_id IN ('941395000000000046', '941395000000000047');
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_acct;
    IF v_bal <> v_start + 600 + v_week1
       OR NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_pend AND status = 'taken_down')
       OR (SELECT (detail->>'refund')::BIGINT FROM discordsh.moderation_log
            WHERE detail->>'booking_id' = v_pend) <> 0 THEN
        RAISE EXCEPTION 'fail: balance % after a running and a banned listing went, expected %', v_bal, v_start + 600 + v_week1;
    END IF;

    -- A listing going in a cascade leaves its ads to the sweep.
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid, status)
    VALUES (v_slot, '941395000000000044', v_d, v_this, v_this, 'h', 'b', 300, 'approved')
    RETURNING booking_id INTO v_gone;
    INSERT INTO cascade_from VALUES ('941395000000000044');
    DELETE FROM cascade_from;
    IF EXISTS (SELECT 1 FROM discordsh.listings WHERE listing_id = '941395000000000044')
       OR NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings
                       WHERE booking_id = v_gone AND status = 'approved' AND listing_id IS NULL) THEN
        RAISE EXCEPTION 'fail: a cascaded listing delete touched its ads';
    END IF;
    PERFORM discordsh.service_ad_sweep();
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings WHERE booking_id = v_gone AND status = 'taken_down')
       OR (SELECT (detail->>'refund')::BIGINT FROM discordsh.moderation_log
            WHERE detail->>'booking_id' = v_gone) <> v_week1 THEN
        RAISE EXCEPTION 'fail: the sweep did not end an ad whose listing went';
    END IF;

    UPDATE discordsh.ad_slots SET active = false;
END;
$$;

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
        'discordsh.service_ad_sweep()'
    ] LOOP
        IF has_function_privilege('anon', f, 'EXECUTE') OR has_function_privilege('authenticated', f, 'EXECUTE') THEN
            RAISE EXCEPTION 'fail: % is callable by a client role', f;
        END IF;
    END LOOP;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('discordsh.service_ad_sweep()') IS NOT NULL
       OR to_regprocedure('discordsh.service_staff_ad_takedown(UUID, TEXT, TEXT, BOOLEAN)') IS NOT NULL
       OR to_regprocedure('discordsh.ad_close(TEXT, TEXT, TEXT, UUID)') IS NULL THEN
        RAISE EXCEPTION 'fail: the ad functions were not rolled back';
    END IF;
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'discordsh' AND table_name = 'ad_bookings'
                  AND (column_name = 'started_at' OR (column_name = 'listing_id' AND is_nullable = 'YES'))) THEN
        RAISE EXCEPTION 'fail: ad_bookings kept its new shape';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings
                    WHERE buyer_id = 'da395000-0000-4000-8000-000000000041' AND status = 'taken_down') THEN
        RAISE EXCEPTION 'fail: rollback dropped a booking that still has its listing';
    END IF;
END;
$$;

DELETE FROM discordsh.ad_bookings WHERE buyer_id IN
    ('da395000-0000-4000-8000-000000000041', 'da395000-0000-4000-8000-000000000042',
     'da395000-0000-4000-8000-000000000044');
DELETE FROM staff.members WHERE user_id = 'da395000-0000-4000-8000-000000000043';
DELETE FROM discordsh.listings WHERE listing_id IN
    ('941395000000000041', '941395000000000042', '941395000000000043', '941395000000000044', '941395000000000045',
     '941395000000000046', '941395000000000047', '941395000000000048');
