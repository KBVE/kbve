-- Companion test fixtures for 20261106120000_discordsh_vanity_free_names.
-- Run via: ./test-migration.sh 20261106120000_discordsh_vanity_free_names
--
-- Names bought under the old rules keep their holders and get their unused
-- rent back; open sales are stopped, or settled by the sweep once they close.
-- New long names cost nothing, cannot be sold, need a live listing and are
-- capped per account, and they run the old clock only once they point at
-- nothing. Short names do not change.

-- SEED

DELETE FROM discordsh.listings WHERE listing_id LIKE '94100000000000000%';
DELETE FROM staff.members WHERE user_id = 'd9100000-0000-4000-8000-000000000009';

DROP TABLE IF EXISTS public.vanity_free_run;
CREATE TABLE public.vanity_free_run AS SELECT clock_timestamp() AS started;

INSERT INTO auth.users (id) VALUES
    ('d9100000-0000-4000-8000-000000000001'),
    ('d9100000-0000-4000-8000-000000000002'),
    ('d9100000-0000-4000-8000-000000000003'),
    ('d9100000-0000-4000-8000-000000000009')
ON CONFLICT (id) DO NOTHING;

SELECT * FROM discordsh.service_submit_server(
    'd9100000-0000-4000-8000-000000000001', '941000000000000001',
    'Holder Guild', 'The holder''s server', 'freeholder');
SELECT * FROM discordsh.service_submit_server(
    'd9100000-0000-4000-8000-000000000002', '941000000000000002',
    'Buyer Guild', 'The buyer''s server', 'freebuyer');
SELECT * FROM discordsh.service_submit_server(
    'd9100000-0000-4000-8000-000000000003', '941000000000000003',
    'Newcomer Guild', 'The newcomer''s server', 'freenewcomer');
UPDATE discordsh.listings SET status = 1 WHERE listing_id LIKE '94100000000000000%';

INSERT INTO staff.members (user_id, permissions) VALUES ('d9100000-0000-4000-8000-000000000009', 2);

DO $$
DECLARE
    v_holder UUID := wallet.ensure_user_account('d9100000-0000-4000-8000-000000000001');
    v_buyer  UUID := wallet.ensure_user_account('d9100000-0000-4000-8000-000000000002');
    u1       UUID := 'd9100000-0000-4000-8000-000000000001';
    v_item   UUID;
    v_market BIGINT;
    n        TEXT;
    r        RECORD;
BEGIN
    PERFORM wallet.service_credit(v_holder, 'credits', 5000, 'admin', 'test', 'test', NULL, gen_random_uuid());
    PERFORM wallet.service_credit(v_buyer, 'khash', 5000, 'admin', 'test', 'test', NULL, gen_random_uuid());

    SELECT * INTO r FROM discordsh.service_vanity_claim(u1, 'long-paid', '941000000000000001');
    IF NOT r.success THEN RAISE EXCEPTION 'seed: %', r; END IF;
    PERFORM discordsh.service_vanity_renew(u1, 'long-paid', 2);
    FOREACH n IN ARRAY ARRAY['long-nowhere', 'long-sale', 'long-behind'] LOOP
        SELECT * INTO r FROM discordsh.service_vanity_claim(u1, n);
        IF NOT r.success THEN RAISE EXCEPTION 'seed: %', r; END IF;
    END LOOP;
    SELECT * INTO r FROM discordsh.service_vanity_claim(u1, 'long-closing', '941000000000000001');
    IF NOT r.success THEN RAISE EXCEPTION 'seed: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_claim(u1, 'abcd', '941000000000000001');
    IF NOT r.success THEN RAISE EXCEPTION 'seed: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_staff_vanity_grant(
        'd9100000-0000-4000-8000-000000000009', 'long-granted', u1, 12);
    IF NOT r.success THEN RAISE EXCEPTION 'seed: %', r; END IF;

    UPDATE discordsh.vanities SET paid_until = NOW() - INTERVAL '20 days' WHERE name = 'long-behind';

    -- An open sale with a bid on it.
    SELECT item_id INTO v_item FROM discordsh.vanity_holder('long-sale');
    v_market := wallet.service_create_listing_with_item(
        v_holder, v_item, 1, 'khash', 500, 100, NOW() + INTERVAL '2 days', gen_random_uuid());
    PERFORM wallet.service_place_bid(v_market, v_buyer, 200, gen_random_uuid());

    -- A sale already past its end that the market has not closed: cancel refuses it.
    SELECT item_id INTO v_item FROM discordsh.vanity_holder('long-closing');
    v_market := wallet.service_create_listing_with_item(
        v_holder, v_item, 1, 'khash', NULL, 100, NOW() + INTERVAL '2 days', gen_random_uuid());
    PERFORM wallet.service_place_bid(v_market, v_buyer, 150, gen_random_uuid());
    UPDATE wallet.listing SET created_at = NOW() - INTERVAL '2 hours', expires_at = NOW() - INTERVAL '1 minute'
     WHERE id = v_market;

    -- A short name on sale, which must not notice any of this.
    SELECT item_id INTO v_item FROM discordsh.vanity_holder('abcd');
    PERFORM wallet.service_create_listing_with_item(
        v_holder, v_item, 1, 'khash', 500, NULL, NOW() + INTERVAL '2 days', gen_random_uuid());
END;
$$;

-- ASSERT_AFTER_UP

CREATE FUNCTION pg_temp.refunded(p_name TEXT, p_account UUID)
RETURNS BIGINT LANGUAGE sql AS $$
    SELECT coalesce(sum(l.delta), 0)::BIGINT FROM wallet.ledger l
     WHERE l.ref_type = 'discordsh_vanity:' || p_name
       AND l.account_id = p_account AND l.delta > 0
       AND l.created_at >= (SELECT started FROM public.vanity_free_run)
$$;

DO $$
DECLARE
    u1       UUID := 'd9100000-0000-4000-8000-000000000001';
    u2       UUID := 'd9100000-0000-4000-8000-000000000002';
    u3       UUID := 'd9100000-0000-4000-8000-000000000003';
    staff    UUID := 'd9100000-0000-4000-8000-000000000009';
    v_holder UUID := wallet.ensure_user_account(u1);
    v_buyer  UUID := wallet.ensure_user_account(u2);
    v_new    UUID := wallet.ensure_user_account(u3);
    v_until  TIMESTAMPTZ;
    v_before BIGINT;
    v_item   UUID;
    v_market BIGINT;
    r RECORD;
BEGIN
    -- The one threshold, and the wording of a check.
    IF discordsh.vanity_rent('ab') <> 1000 OR discordsh.vanity_rent('abc') <> 300
       OR discordsh.vanity_rent('abcd') <> 100 OR discordsh.vanity_rent('abcde') <> 100
       OR discordsh.vanity_rent('abcdef') <> 0 OR discordsh.vanity_rent(repeat('a', 32)) <> 0 THEN
        RAISE EXCEPTION 'fail: rent tiers';
    END IF;
    IF discordsh.vanity_free_length() <> 6 OR discordsh.vanity_free_cap() <> 3 THEN
        RAISE EXCEPTION 'fail: constants';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_check('abcdef');
    IF NOT r.available OR r.rent <> 0 OR r.message NOT LIKE '%is available at no cost%' THEN
        RAISE EXCEPTION 'fail: check of a free name: %', r;
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_check('abcde');
    IF NOT r.available OR r.rent <> 100 OR r.message NOT LIKE '%is available for 100 credits a month.' THEN
        RAISE EXCEPTION 'fail: check of a rented name: %', r;
    END IF;

    -- A paid name that points somewhere: kept, refunded, no clock.
    SELECT * INTO r FROM discordsh.vanity_holder('long-paid');
    IF r.user_id <> u1 THEN RAISE EXCEPTION 'fail: long-paid changed hands'; END IF;
    IF pg_temp.refunded('long-paid', v_holder) NOT BETWEEN 299 AND 300 THEN
        RAISE EXCEPTION 'fail: long-paid refund: %', pg_temp.refunded('long-paid', v_holder);
    END IF;
    IF isfinite((SELECT paid_until FROM discordsh.vanities WHERE name = 'long-paid')) THEN
        RAISE EXCEPTION 'fail: long-paid still has a clock';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_mine(u1) WHERE name = 'long-paid';
    IF r.paid_until IS NOT NULL OR r.state <> 'active' OR r.rent <> 0 THEN
        RAISE EXCEPTION 'fail: long-paid in mine: %', r;
    END IF;
    IF (SELECT listing_id FROM discordsh.service_vanity_resolve('long-paid')) <> '941000000000000001' THEN
        RAISE EXCEPTION 'fail: long-paid stopped resolving';
    END IF;

    -- One that points nowhere: kept and refunded, its clock from now.
    IF pg_temp.refunded('long-nowhere', v_holder) NOT BETWEEN 99 AND 100 THEN
        RAISE EXCEPTION 'fail: long-nowhere refund: %', pg_temp.refunded('long-nowhere', v_holder);
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_mine(u1) WHERE name = 'long-nowhere';
    IF r.state <> 'grace' OR r.paid_until < NOW() - INTERVAL '1 hour' THEN
        RAISE EXCEPTION 'fail: long-nowhere clock: %', r;
    END IF;

    -- One already behind: nothing to refund, a fresh clock.
    IF pg_temp.refunded('long-behind', v_holder) <> 0 THEN RAISE EXCEPTION 'fail: long-behind refunded'; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_mine(u1) WHERE name = 'long-behind';
    IF r.state <> 'grace' OR r.paid_until < NOW() - INTERVAL '1 hour' THEN
        RAISE EXCEPTION 'fail: long-behind clock: %', r;
    END IF;

    -- A granted one: never refunded, its time stands with no listing.
    IF pg_temp.refunded('long-granted', v_holder) <> 0 THEN RAISE EXCEPTION 'fail: granted time refunded'; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_mine(u1) WHERE name = 'long-granted';
    IF r.state <> 'active' OR r.paid_until < NOW() + INTERVAL '300 days' THEN
        RAISE EXCEPTION 'fail: long-granted clock: %', r;
    END IF;

    -- An open sale: cancelled, its bid refunded, the name back with its holder.
    SELECT * INTO r FROM discordsh.vanity_holder('long-sale');
    IF r.state <> 'held' OR r.user_id <> u1 THEN RAISE EXCEPTION 'fail: long-sale not returned: %', r; END IF;
    v_item := r.item_id;
    SELECT id INTO v_market FROM wallet.listing WHERE item_id = v_item;
    IF (SELECT status FROM wallet.listing WHERE id = v_market) <> 'cancelled' THEN
        RAISE EXCEPTION 'fail: long-sale still on the market';
    END IF;
    IF (SELECT status FROM wallet.bid WHERE listing_id = v_market) <> 'refunded' THEN
        RAISE EXCEPTION 'fail: long-sale bid not refunded';
    END IF;
    IF pg_temp.refunded('long-sale', v_holder) NOT BETWEEN 99 AND 100 THEN
        RAISE EXCEPTION 'fail: long-sale refund';
    END IF;

    -- A sale that could not be stopped waits, then the refund finds its buyer.
    SELECT * INTO r FROM discordsh.vanity_holder('long-closing');
    IF r.state <> 'listing_escrow' OR pg_temp.refunded('long-closing', v_holder) <> 0 THEN
        RAISE EXCEPTION 'fail: long-closing was settled mid-sale: %', r;
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF r.skipped < 1 THEN RAISE EXCEPTION 'fail: the sweep did not skip a closing sale: %', r; END IF;
    PERFORM wallet.service_expire_listings();
    SELECT * INTO r FROM discordsh.vanity_holder('long-closing');
    IF r.user_id <> u2 OR r.state <> 'held' THEN RAISE EXCEPTION 'fail: long-closing not sold: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF r.settled < 1 THEN RAISE EXCEPTION 'fail: sweep did not settle long-closing: %', r; END IF;
    IF pg_temp.refunded('long-closing', v_buyer) NOT BETWEEN 99 AND 100
       OR pg_temp.refunded('long-closing', v_holder) <> 0 THEN
        RAISE EXCEPTION 'fail: long-closing refund went to the wrong account';
    END IF;
    -- Its pointer is the seller's, so the buyer's clock runs until they re-point it.
    SELECT * INTO r FROM discordsh.service_vanity_mine(u2) WHERE name = 'long-closing';
    IF r.state <> 'grace' THEN RAISE EXCEPTION 'fail: buyer of a pointed name: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_attach(u2, 'long-closing', '941000000000000002');
    IF NOT r.success OR isfinite((SELECT paid_until FROM discordsh.vanities WHERE name = 'long-closing')) THEN
        RAISE EXCEPTION 'fail: re-pointing did not stop the clock: %', r;
    END IF;

    -- A short name on sale is left exactly as it was.
    SELECT * INTO r FROM discordsh.vanity_holder('abcd');
    IF r.state <> 'listing_escrow' OR pg_temp.refunded('abcd', v_holder) <> 0 THEN
        RAISE EXCEPTION 'fail: abcd was touched: %', r;
    END IF;
    SELECT paid_until INTO v_until FROM discordsh.vanities WHERE name = 'abcd';
    IF NOT isfinite(v_until) OR v_until < NOW() + INTERVAL '29 days' THEN
        RAISE EXCEPTION 'fail: abcd clock moved';
    END IF;
    SELECT credits INTO v_before FROM wallet.balance WHERE account_id = v_holder;
    SELECT * INTO r FROM discordsh.service_vanity_renew(u1, 'abcd', 1);
    IF NOT r.success OR r.paid_until <> v_until + INTERVAL '30 days' THEN
        RAISE EXCEPTION 'fail: abcd renew: %', r;
    END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_holder) <> v_before - 100 THEN
        RAISE EXCEPTION 'fail: abcd renew charge';
    END IF;

    -- Claiming: a live listing of your own, or nothing.
    SELECT * INTO r FROM discordsh.service_vanity_claim(u3, 'freeone');
    IF r.success OR r.message NOT LIKE 'A free name has to point%' THEN RAISE EXCEPTION 'fail: no listing: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_claim(u3, 'freeone', '941000000000000001');
    IF r.success THEN RAISE EXCEPTION 'fail: claimed on another''s listing'; END IF;
    UPDATE discordsh.listings SET status = 3 WHERE listing_id = '941000000000000003';
    SELECT * INTO r FROM discordsh.service_vanity_claim(u3, 'freeone', '941000000000000003');
    IF r.success THEN RAISE EXCEPTION 'fail: claimed on a hidden listing'; END IF;
    UPDATE discordsh.listings SET status = 1 WHERE listing_id = '941000000000000003';
    IF discordsh.vanity_taken('freeone') THEN RAISE EXCEPTION 'fail: a refused claim left something'; END IF;

    -- It costs nothing: this account has no credits at all.
    SELECT * INTO r FROM discordsh.service_vanity_claim(u3, 'FreeOne', '941000000000000003');
    IF NOT r.success OR r.paid_until IS NOT NULL OR r.name <> 'freeone' THEN RAISE EXCEPTION 'fail: free claim: %', r; END IF;
    IF EXISTS (SELECT 1 FROM wallet.ledger WHERE account_id = v_new AND ref_type = 'discordsh_vanity:freeone') THEN
        RAISE EXCEPTION 'fail: a free claim touched the ledger';
    END IF;
    IF (SELECT listing_id FROM discordsh.service_vanity_resolve('freeone')) <> '941000000000000003' THEN
        RAISE EXCEPTION 'fail: a free name does not resolve';
    END IF;

    -- The cap, counting free names only.
    PERFORM discordsh.service_vanity_claim(u3, 'freetwo', '941000000000000003');
    PERFORM discordsh.service_vanity_claim(u3, 'freethree', '941000000000000003');
    SELECT * INTO r FROM discordsh.service_vanity_claim(u3, 'freefour', '941000000000000003');
    IF r.success OR r.message NOT LIKE 'You hold 3 free names%' THEN RAISE EXCEPTION 'fail: cap: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_claim(u3, 'abcde', '941000000000000003');
    IF r.success OR r.message NOT LIKE 'Not enough credits%' THEN
        RAISE EXCEPTION 'fail: the free cap stopped a rented name: %', r;
    END IF;

    -- Not stock for the market, and nothing to renew.
    SELECT item_id INTO v_item FROM discordsh.vanity_holder('freeone');
    BEGIN
        PERFORM wallet.service_create_listing_with_item(
            v_new, v_item, 1, 'khash', 500, NULL, NOW() + INTERVAL '2 days', gen_random_uuid());
        RAISE EXCEPTION 'fail: a free name went on sale';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%free name, so it cannot be sold%' THEN RAISE; END IF;
    END;
    SELECT * INTO r FROM discordsh.service_vanity_renew(u3, 'freeone', 1);
    IF r.success OR r.message NOT LIKE '%has no rent to renew%' THEN RAISE EXCEPTION 'fail: free renew: %', r; END IF;

    -- A listing going dark starts the clock before the sweep has been by, and
    -- coming back stops it.
    UPDATE discordsh.listings SET status = 3 WHERE listing_id = '941000000000000003';
    SELECT * INTO r FROM discordsh.service_vanity_mine(u3) WHERE name = 'freeone';
    IF r.state <> 'grace' OR r.paid_until IS NULL THEN RAISE EXCEPTION 'fail: dark listing, unswept: %', r; END IF;
    PERFORM discordsh.service_vanity_sweep();
    SELECT paid_until INTO v_until FROM discordsh.vanities WHERE name = 'freeone';
    IF NOT isfinite(v_until) OR v_until > NOW() THEN RAISE EXCEPTION 'fail: sweep did not stamp: %', v_until; END IF;
    UPDATE discordsh.vanities SET paid_until = NOW() - INTERVAL '40 days' WHERE name = 'freetwo';
    UPDATE discordsh.listings SET status = 1 WHERE listing_id = '941000000000000003';
    IF (SELECT state FROM discordsh.service_vanity_mine(u3) WHERE name = 'freeone') <> 'active' THEN
        RAISE EXCEPTION 'fail: a listing back live did not stop the clock';
    END IF;
    -- A live pointer outranks a stale stamp, however old.
    PERFORM discordsh.service_vanity_sweep();
    IF NOT discordsh.vanity_taken('freetwo') THEN RAISE EXCEPTION 'fail: a pointed name was released'; END IF;
    IF isfinite((SELECT paid_until FROM discordsh.vanities WHERE name = 'freeone'))
       OR isfinite((SELECT paid_until FROM discordsh.vanities WHERE name = 'freetwo')) THEN
        RAISE EXCEPTION 'fail: sweep left a stale clock';
    END IF;

    -- Pointing it nowhere runs grace and hold, and can be undone during both.
    SELECT * INTO r FROM discordsh.service_vanity_attach(u3, 'freeone', NULL);
    IF NOT r.success OR r.message NOT LIKE '%within 37 days%' THEN RAISE EXCEPTION 'fail: unpoint: %', r; END IF;
    IF NOT isfinite((SELECT paid_until FROM discordsh.vanities WHERE name = 'freeone')) THEN
        RAISE EXCEPTION 'fail: unpointing did not start the clock';
    END IF;
    UPDATE discordsh.vanities SET paid_until = NOW() - INTERVAL '10 days' WHERE name = 'freeone';
    IF (SELECT state FROM discordsh.service_vanity_mine(u3) WHERE name = 'freeone') <> 'held' THEN
        RAISE EXCEPTION 'fail: free name not held';
    END IF;
    PERFORM discordsh.service_vanity_sweep();
    IF NOT discordsh.vanity_taken('freeone') THEN RAISE EXCEPTION 'fail: released during its hold'; END IF;
    PERFORM discordsh.service_vanity_attach(u3, 'freeone', '941000000000000003');
    IF (SELECT state FROM discordsh.service_vanity_mine(u3) WHERE name = 'freeone') <> 'active'
       OR NOT EXISTS (SELECT 1 FROM discordsh.service_vanity_resolve('freeone')) THEN
        RAISE EXCEPTION 'fail: re-pointing a held name did not bring it back';
    END IF;

    -- Dead long enough, it returns and the cap has room again.
    PERFORM discordsh.service_vanity_attach(u3, 'freeone', NULL);
    UPDATE discordsh.vanities SET paid_until = NOW() - INTERVAL '38 days' WHERE name = 'freeone';
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF r.released <> 1 OR discordsh.vanity_taken('freeone') THEN RAISE EXCEPTION 'fail: dead name not released: %', r; END IF;
    IF NOT (SELECT available FROM discordsh.service_vanity_check('freeone')) THEN
        RAISE EXCEPTION 'fail: released name not available';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_claim(u3, 'freefour', '941000000000000003');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: cap did not free up: %', r; END IF;

    -- Staff: a free name reclaims with nothing to refund, and a grant ignores the cap.
    SELECT * INTO r FROM discordsh.service_staff_vanity_reclaim(staff, 'freefour', 'test reclaim', false);
    IF NOT r.success OR r.message NOT LIKE '%0 credits refunded%' THEN RAISE EXCEPTION 'fail: reclaim free: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_staff_vanity_grant(staff, 'freefive', u1, 1);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: grant past the cap: %', r; END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    r RECORD;
BEGIN
    IF to_regprocedure('discordsh.vanity_settle_free(text)') IS NOT NULL
       OR to_regprocedure('discordsh.vanity_rate(text)') IS NOT NULL
       OR to_regprocedure('discordsh.vanity_free_length()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: free-name helpers survived rollback';
    END IF;
    IF discordsh.vanity_rent('abcdef') <> 100 THEN RAISE EXCEPTION 'fail: rent not restored'; END IF;
    IF (SELECT message FROM discordsh.service_vanity_check('abcdef')) <> 'discord.sh/abcdef is free: 100 credits a month.' THEN
        RAISE EXCEPTION 'fail: check not restored';
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.vanities WHERE NOT isfinite(paid_until)) THEN
        RAISE EXCEPTION 'fail: a name kept its infinite clock';
    END IF;
    SELECT paid_until, free_until INTO r FROM discordsh.vanities WHERE name = 'long-paid';
    IF r.paid_until < NOW() + INTERVAL '29 days' OR r.free_until <> r.paid_until THEN
        RAISE EXCEPTION 'fail: rolled-back name has no granted month: %', r;
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF r.released <> 0 THEN RAISE EXCEPTION 'fail: old sweep released: %', r; END IF;
    IF NOT has_function_privilege('service_role', 'discordsh.service_vanity_sweep(integer)', 'EXECUTE')
       OR has_function_privilege('anon', 'discordsh.service_vanity_sweep(integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: sweep grants not restored';
    END IF;

    FOR r IN SELECT name FROM discordsh.vanities ORDER BY name LOOP
        PERFORM discordsh.service_staff_vanity_reclaim(
            'd9100000-0000-4000-8000-000000000009', r.name, 'test cleanup', false);
    END LOOP;
    IF EXISTS (SELECT 1 FROM discordsh.vanities) THEN
        RAISE EXCEPTION 'fail: names left behind: %', (SELECT array_agg(name) FROM discordsh.vanities);
    END IF;
END;
$$;

DELETE FROM discordsh.moderation_log WHERE action = 'vanity'
    AND actor_id = 'd9100000-0000-4000-8000-000000000009';
DELETE FROM staff.members WHERE user_id = 'd9100000-0000-4000-8000-000000000009';
DROP TABLE public.vanity_free_run;
