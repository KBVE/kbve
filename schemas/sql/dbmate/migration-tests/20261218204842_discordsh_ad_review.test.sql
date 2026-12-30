-- Companion test fixtures for 20261218204842_discordsh_ad_review.
-- Run via: ./test-migration.sh 20261218204842_discordsh_ad_review
--
-- A rejected ad is refunded once, in full, and frees its weeks; only staff
-- decide; a cancel and a reject cannot both refund; a listing that may no
-- longer advertise is not approved; a booking key answers only for itself.

-- SEED

DELETE FROM discordsh.listings WHERE listing_id IN ('941395000000000011', '941395000000000012');
INSERT INTO auth.users (id) VALUES
    ('da395000-0000-4000-8000-000000000011'),
    ('da395000-0000-4000-8000-000000000012'),
    ('da395000-0000-4000-8000-000000000013')
ON CONFLICT (id) DO NOTHING;
INSERT INTO staff.members (user_id, permissions)
VALUES ('da395000-0000-4000-8000-000000000013', 2)
ON CONFLICT (user_id) DO UPDATE SET permissions = 2;
INSERT INTO discordsh.listings (listing_id, kind, owner_id, name, summary, categories, status) VALUES
    ('941395000000000011', 'server', 'da395000-0000-4000-8000-000000000011', 'A one', 'Ads', '{1}', 1),
    ('941395000000000012', 'server', 'da395000-0000-4000-8000-000000000012', 'B one', 'Ads', '{1}', 1);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_a     UUID := 'da395000-0000-4000-8000-000000000011';
    v_b     UUID := 'da395000-0000-4000-8000-000000000012';
    v_staff UUID := 'da395000-0000-4000-8000-000000000013';
    v_acct  UUID := wallet.ensure_user_account('da395000-0000-4000-8000-000000000011');
    v_w2    DATE := discordsh.ad_this_week() + 14;
    v_key   UUID := gen_random_uuid();
    v_start BIGINT;
    v_bal   BIGINT;
    v_id    TEXT;
    v_id2   TEXT;
    r       RECORD;
BEGIN
    PERFORM wallet.service_credit(v_acct, 'credits', 5000, 'admin', 'ad test', NULL, NULL, gen_random_uuid());
    PERFORM wallet.service_credit(wallet.ensure_user_account(v_b), 'credits', 5000, 'admin', 'ad test', NULL, NULL, gen_random_uuid());
    SELECT credits INTO v_start FROM wallet.balance WHERE account_id = v_acct;
    UPDATE discordsh.ad_slots SET active = true WHERE category = 1 OR surface = 'servers';

    SELECT * INTO r FROM discordsh.service_ad_book(v_a, '941395000000000011', 'category', 1::SMALLINT, v_w2, 2, 'h', 'b', v_key);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: booking: %', r.message; END IF;
    v_id := r.booking_id;

    -- The key answers for this booking only.
    SELECT * INTO r FROM discordsh.service_ad_book(v_a, '941395000000000011', 'category', 1::SMALLINT, v_w2, 2, 'h', 'b', v_key);
    IF NOT r.success OR r.booking_id <> v_id THEN RAISE EXCEPTION 'fail: a retry: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_ad_book(v_a, '941395000000000011', 'category', 1::SMALLINT, v_w2, 1, 'h', 'b', v_key);
    IF r.success THEN RAISE EXCEPTION 'fail: a key answered for other weeks'; END IF;
    SELECT * INTO r FROM discordsh.service_ad_book(v_a, '941395000000000011', 'servers', NULL, v_w2, 2, 'h', 'b', v_key);
    IF r.success THEN RAISE EXCEPTION 'fail: a key answered for another slot'; END IF;

    -- Only staff decide, and a rejection says why.
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_a, v_id, true);
    IF r.success THEN RAISE EXCEPTION 'fail: the buyer approved their own ad'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, false, ' ');
    IF r.success THEN RAISE EXCEPTION 'fail: an ad was rejected without a reason'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, NULL, 'why');
    IF r.success THEN RAISE EXCEPTION 'fail: no decision was taken as one'; END IF;

    -- Rejecting refunds in full once, however often it is asked for.
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, false, 'Misleading headline');
    IF NOT r.success OR r.refunded <> 600 THEN RAISE EXCEPTION 'fail: reject: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, false, 'Misleading headline');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: a retried reject: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_ad_cancel(v_a, v_id);
    IF r.success THEN RAISE EXCEPTION 'fail: a rejected ad was cancelled'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, true);
    IF r.success THEN RAISE EXCEPTION 'fail: a refunded ad was approved'; END IF;
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_acct;
    IF v_bal <> v_start THEN RAISE EXCEPTION 'fail: balance % after a reject, expected %', v_bal, v_start; END IF;
    IF EXISTS (SELECT 1 FROM discordsh.ad_booking_weeks WHERE booking_id = v_id) THEN
        RAISE EXCEPTION 'fail: a rejected ad holds its weeks';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_bookings
                    WHERE booking_id = v_id AND status = 'rejected' AND reviewer_id = v_staff
                      AND reviewed_at IS NOT NULL AND reason = 'Misleading headline') THEN
        RAISE EXCEPTION 'fail: the rejection was not recorded';
    END IF;
    IF (SELECT count(*) FROM discordsh.moderation_log
         WHERE action = 'ad' AND detail->>'booking_id' = v_id) <> 1 THEN
        RAISE EXCEPTION 'fail: one decision is not one log row';
    END IF;

    -- An ended booking's key does not read as booked.
    SELECT * INTO r FROM discordsh.service_ad_book(v_a, '941395000000000011', 'category', 1::SMALLINT, v_w2, 2, 'h', 'b', v_key);
    IF r.success THEN RAISE EXCEPTION 'fail: a rejected booking answered as booked'; END IF;

    -- The freed weeks sell again; approval keeps the money and the weeks.
    SELECT * INTO r FROM discordsh.service_ad_book(v_b, '941395000000000012', 'category', 1::SMALLINT, v_w2, 1, 'h', 'b');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: a rejected ad kept its place: %', r.message; END IF;
    v_id2 := r.booking_id;
    UPDATE discordsh.listings SET status = 3 WHERE listing_id = '941395000000000012';
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id2, true);
    IF r.success THEN RAISE EXCEPTION 'fail: an ad for a hidden listing was approved'; END IF;
    UPDATE discordsh.listings SET status = 1 WHERE listing_id = '941395000000000012';
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id2, true);
    IF NOT r.success OR r.refunded <> 0 THEN RAISE EXCEPTION 'fail: approve: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id2, false, 'Changed my mind');
    IF r.success THEN RAISE EXCEPTION 'fail: an approved ad was rejected'; END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.ad_booking_weeks WHERE booking_id = v_id2) THEN
        RAISE EXCEPTION 'fail: an approved ad lost its week';
    END IF;

    -- A cancel and a reject refund under one key.
    SELECT * INTO r FROM discordsh.service_ad_cancel(v_b, v_id2);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: cancel: %', r; END IF;
    IF discordsh.ad_close(v_id2, 'rejected', 'again') <> 0 THEN
        RAISE EXCEPTION 'fail: a cancelled ad was refunded again';
    END IF;

    -- An ad nobody reviewed before its week is refunded, not approved.
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid)
    SELECT slot_id, '941395000000000011', v_a, v_w2 - 14, v_w2 - 14, 'h', 'b', 300
      FROM discordsh.ad_slots WHERE category = 1
    RETURNING booking_id INTO v_id;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, true);
    IF r.success THEN RAISE EXCEPTION 'fail: a started ad was approved'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_ad_review(v_staff, v_id, false, 'Reviewed too late');
    IF NOT r.success OR r.refunded <> 300 THEN RAISE EXCEPTION 'fail: a late reject: %', r; END IF;

    DELETE FROM discordsh.ad_bookings WHERE buyer_id IN (v_a, v_b);
    UPDATE discordsh.ad_slots SET active = false;
END;
$$;

DO $$
BEGIN
    IF has_function_privilege('authenticated', 'discordsh.service_staff_ad_review(UUID, TEXT, BOOLEAN, TEXT)', 'EXECUTE')
       OR has_function_privilege('anon', 'discordsh.ad_close(TEXT, TEXT, TEXT, UUID)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'discordsh.ad_close(TEXT, TEXT, TEXT, UUID)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: an ad review function is callable by a client role';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('discordsh.service_staff_ad_review(UUID, TEXT, BOOLEAN, TEXT)') IS NOT NULL
       OR to_regprocedure('discordsh.ad_close(TEXT, TEXT, TEXT, UUID)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: an ad review function survived rollback';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.moderation_log
                    WHERE action = 'ad' AND actor_id = 'da395000-0000-4000-8000-000000000013') THEN
        RAISE EXCEPTION 'fail: rollback dropped the staff log';
    END IF;
END;
$$;

DELETE FROM discordsh.moderation_log WHERE actor_id = 'da395000-0000-4000-8000-000000000013';
DELETE FROM staff.members WHERE user_id = 'da395000-0000-4000-8000-000000000013';
DELETE FROM discordsh.listings WHERE listing_id IN ('941395000000000011', '941395000000000012');
