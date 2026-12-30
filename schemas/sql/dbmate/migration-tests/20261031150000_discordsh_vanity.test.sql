-- Companion test fixtures for 20261031150000_discordsh_vanity.
-- Run via: ./test-migration.sh 20261031150000_discordsh_vanity
--
-- A name is claimed for credits, points at its holder's listing, sells on
-- the marketplace with its paid time, follows its new holder, comes off the
-- market when its grace ends, is released when its hold ends, and can be
-- reclaimed by staff with only the paid, unused rent refunded. The guards
-- keep a name on the platform and off the market once its rent is due, and
-- the sweep gets past a sale it cannot stop yet.

-- SEED

DELETE FROM discordsh.listings WHERE listing_id LIKE '9400000000000000%';
DELETE FROM staff.members WHERE user_id = 'd9000000-0000-4000-8000-000000000009';

INSERT INTO auth.users (id) VALUES
    ('d9000000-0000-4000-8000-000000000001'),
    ('d9000000-0000-4000-8000-000000000002'),
    ('d9000000-0000-4000-8000-000000000003'),
    ('d9000000-0000-4000-8000-000000000009')
ON CONFLICT (id) DO NOTHING;

SELECT * FROM discordsh.service_submit_server(
    'd9000000-0000-4000-8000-000000000001', '940000000000000001',
    'Seller Guild', 'The seller''s server', 'sellerguild');
SELECT * FROM discordsh.service_submit_server(
    'd9000000-0000-4000-8000-000000000002', '940000000000000002',
    'Buyer Guild', 'The buyer''s server', 'buyerguild');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_seller UUID := wallet.ensure_user_account('d9000000-0000-4000-8000-000000000001');
    v_buyer  UUID := wallet.ensure_user_account('d9000000-0000-4000-8000-000000000002');
    v_poor   UUID := wallet.ensure_user_account('d9000000-0000-4000-8000-000000000003');
    v_before BIGINT;
    v_until  TIMESTAMPTZ;
    v_item   UUID;
    v_market BIGINT;
    v_key    UUID := gen_random_uuid();
    r RECORD;
    n INTEGER;
BEGIN
    PERFORM wallet.service_credit(v_seller, 'credits', 5000, 'admin', 'test', 'test', NULL, gen_random_uuid());
    PERFORM wallet.service_credit(v_buyer, 'khash', 1000, 'admin', 'test', 'test', NULL, gen_random_uuid());
    PERFORM wallet.service_credit(v_buyer, 'credits', 2000, 'admin', 'test', 'test', NULL, gen_random_uuid());

    -- Prices and the name rules.
    IF discordsh.vanity_rent('mc') <> 1000 OR discordsh.vanity_rent('abc') <> 300
       OR discordsh.vanity_rent('guild') <> 100 THEN
        RAISE EXCEPTION 'fail: rent tiers';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_check('minecraft');
    IF r.available OR r.message <> 'That name is reserved.' THEN RAISE EXCEPTION 'fail: reserved: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_check('a');
    IF r.available THEN RAISE EXCEPTION 'fail: a one-letter name was free'; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_check('a--b');
    IF r.available THEN RAISE EXCEPTION 'fail: a double hyphen was free'; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_check(' MC ');
    IF NOT r.available OR r.name <> 'mc' OR r.rent <> 1000 THEN RAISE EXCEPTION 'fail: check mc: %', r; END IF;

    -- Too poor to claim: nothing charged, nothing minted.
    SELECT * INTO r FROM discordsh.service_vanity_claim('d9000000-0000-4000-8000-000000000003', 'mc');
    IF r.success OR r.message NOT LIKE 'Not enough credits%' THEN RAISE EXCEPTION 'fail: poor claim: %', r; END IF;
    IF discordsh.vanity_taken('mc') THEN RAISE EXCEPTION 'fail: poor claim left something behind'; END IF;

    -- Someone else's listing cannot be pointed at.
    SELECT * INTO r FROM discordsh.service_vanity_claim('d9000000-0000-4000-8000-000000000001', 'mc', '940000000000000002');
    IF r.success THEN RAISE EXCEPTION 'fail: claimed pointing at another''s listing'; END IF;

    SELECT credits INTO v_before FROM wallet.balance WHERE account_id = v_seller;
    SELECT * INTO r FROM discordsh.service_vanity_claim('d9000000-0000-4000-8000-000000000001', 'MC', '940000000000000001');
    IF NOT r.success OR r.name <> 'mc' THEN RAISE EXCEPTION 'fail: claim: %', r; END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_seller) <> v_before - 1000 THEN
        RAISE EXCEPTION 'fail: claim did not charge 1000 credits';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_claim('d9000000-0000-4000-8000-000000000002', 'mc');
    IF r.success OR r.message <> 'That name is taken.' THEN RAISE EXCEPTION 'fail: double claim: %', r; END IF;

    SELECT * INTO r FROM discordsh.service_vanity_resolve('mc');
    IF r.listing_id IS DISTINCT FROM '940000000000000001' OR r.invite_code <> 'sellerguild' THEN
        RAISE EXCEPTION 'fail: resolve to seller: %', r;
    END IF;

    -- Renewing adds to what is paid; the same key twice charges once.
    SELECT paid_until INTO v_until FROM discordsh.vanities WHERE name = 'mc';
    SELECT credits INTO v_before FROM wallet.balance WHERE account_id = v_seller;
    SELECT * INTO r FROM discordsh.service_vanity_renew('d9000000-0000-4000-8000-000000000001', 'mc', 2, v_key);
    IF NOT r.success OR r.paid_until <> v_until + INTERVAL '60 days' THEN RAISE EXCEPTION 'fail: renew: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_renew('d9000000-0000-4000-8000-000000000001', 'mc', 2, v_key);
    IF NOT r.success OR r.paid_until <> v_until + INTERVAL '60 days' THEN RAISE EXCEPTION 'fail: replayed renew: %', r; END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_seller) <> v_before - 2000 THEN
        RAISE EXCEPTION 'fail: a replayed renew charged again';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_renew('d9000000-0000-4000-8000-000000000002', 'mc', 1);
    IF r.success THEN RAISE EXCEPTION 'fail: a stranger renewed'; END IF;
    v_until := v_until + INTERVAL '60 days';

    -- A key spent on one renewal does not answer for another.
    SELECT * INTO r FROM discordsh.service_vanity_renew('d9000000-0000-4000-8000-000000000001', 'mc', 1, v_key);
    IF r.success THEN RAISE EXCEPTION 'fail: a spent key renewed a different term: %', r; END IF;
    IF (SELECT paid_until FROM discordsh.vanities WHERE name = 'mc') <> v_until THEN
        RAISE EXCEPTION 'fail: a refused key moved paid_until';
    END IF;

    -- A name cannot leave the platform, nor be made by anything else.
    SELECT item_id INTO v_item FROM discordsh.vanity_holder('mc');
    BEGIN
        UPDATE inventory.item SET state = 'transit_out' WHERE id = v_item;
        RAISE EXCEPTION 'fail: a name was withdrawn';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        INSERT INTO inventory.item (owner_account, kind, ref, qty, nbt, state, source)
        VALUES (v_buyer, 'discordsh_vanity', 'forged', 1, '{"name":"forged"}', 'held', 'game_bridge');
        RAISE EXCEPTION 'fail: a name was forged';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;

    -- Nothing comes back from consumed.
    PERFORM discordsh.vanity_mint(v_poor, 'gone-name', '{}');
    UPDATE inventory.item SET state = 'consumed' WHERE kind = 'discordsh_vanity' AND ref = 'gone-name';
    BEGIN
        UPDATE inventory.item SET state = 'held' WHERE kind = 'discordsh_vanity' AND ref = 'gone-name';
        RAISE EXCEPTION 'fail: a consumed name came back';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;

    -- A sale must end by the end of grace.
    BEGIN
        PERFORM wallet.service_create_listing_with_item(
            v_seller, v_item, 1, 'khash', 500, NULL, NOW() + INTERVAL '2 days', gen_random_uuid());
    EXCEPTION WHEN OTHERS THEN
        RAISE EXCEPTION 'fail: an in-bounds sale was refused: %', SQLERRM;
    END;
    SELECT id INTO v_market FROM wallet.listing WHERE item_id = v_item AND status = 'active';
    IF NOT (SELECT for_sale FROM discordsh.service_vanity_mine('d9000000-0000-4000-8000-000000000001') WHERE name = 'mc') THEN
        RAISE EXCEPTION 'fail: listed name not shown for sale';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.service_vanity_resolve('mc')) THEN
        RAISE EXCEPTION 'fail: a name for sale stopped working';
    END IF;

    -- Sold: escrow, settle, a new item for the buyer.
    PERFORM wallet.service_buy_now(v_market, v_buyer, gen_random_uuid());
    SELECT * INTO r FROM discordsh.vanity_holder('mc');
    IF r.user_id <> 'd9000000-0000-4000-8000-000000000002' OR r.item_id = v_item THEN
        RAISE EXCEPTION 'fail: buyer does not hold mc: %', r;
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.service_vanity_resolve('mc')) THEN
        RAISE EXCEPTION 'fail: a sold name still shows the seller''s listing';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_mine('d9000000-0000-4000-8000-000000000002');
    IF r.name <> 'mc' OR r.paid_until <> v_until OR r.listing_id IS NOT NULL THEN
        RAISE EXCEPTION 'fail: buyer''s view: %', r;
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.service_vanity_mine('d9000000-0000-4000-8000-000000000001')) THEN
        RAISE EXCEPTION 'fail: seller still lists mc';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_attach('d9000000-0000-4000-8000-000000000001', 'mc', '940000000000000001');
    IF r.success THEN RAISE EXCEPTION 'fail: seller re-pointed a sold name'; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_attach('d9000000-0000-4000-8000-000000000002', 'mc', '940000000000000002');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: buyer attach: %', r; END IF;
    IF (SELECT listing_id FROM discordsh.service_vanity_resolve('mc')) <> '940000000000000002' THEN
        RAISE EXCEPTION 'fail: resolve to buyer';
    END IF;

    -- Rent due: still resolves in grace, but cannot be put up for sale.
    UPDATE discordsh.vanities SET paid_until = NOW() - INTERVAL '1 day' WHERE name = 'mc';
    IF NOT EXISTS (SELECT 1 FROM discordsh.service_vanity_resolve('mc')) THEN
        RAISE EXCEPTION 'fail: a name in grace stopped working';
    END IF;
    SELECT item_id INTO v_item FROM discordsh.vanity_holder('mc');
    BEGIN
        PERFORM wallet.service_create_listing_with_item(
            v_buyer, v_item, 1, 'khash', 500, NULL, NOW() + INTERVAL '2 days', gen_random_uuid());
        RAISE EXCEPTION 'fail: a name with rent due was put up for sale';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%rent due%' THEN RAISE; END IF;
    END;

    -- A sale left open past grace (only staff edits make one) is taken off.
    UPDATE discordsh.vanities SET paid_until = NOW() + INTERVAL '5 days' WHERE name = 'mc';
    PERFORM wallet.service_create_listing_with_item(
        v_buyer, v_item, 1, 'khash', 500, NULL, NOW() + INTERVAL '2 days', gen_random_uuid());
    SELECT id INTO v_market FROM wallet.listing WHERE item_id = v_item AND status = 'active';
    UPDATE discordsh.vanities SET paid_until = NOW() - INTERVAL '8 days' WHERE name = 'mc';
    IF EXISTS (SELECT 1 FROM discordsh.service_vanity_resolve('mc')) THEN
        RAISE EXCEPTION 'fail: a held name still works';
    END IF;
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF r.unlisted <> 1 OR r.released <> 0 THEN RAISE EXCEPTION 'fail: sweep at grace end: %', r; END IF;
    IF (SELECT status FROM wallet.listing WHERE id = v_market) <> 'cancelled' THEN
        RAISE EXCEPTION 'fail: lapsed name still on the market';
    END IF;

    -- Renewing a held name pays from now, not for the lapse.
    SELECT * INTO r FROM discordsh.service_vanity_renew('d9000000-0000-4000-8000-000000000002', 'mc', 1);
    IF NOT r.success OR r.paid_until < NOW() + INTERVAL '29 days' OR r.paid_until > NOW() + INTERVAL '31 days' THEN
        RAISE EXCEPTION 'fail: renew after lapse: %', r;
    END IF;

    -- A sale the market has not closed yet does not stop the sweep: that
    -- name waits, the other lapsed name is released.
    SELECT * INTO r FROM discordsh.service_vanity_claim('d9000000-0000-4000-8000-000000000001', 'other-name');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: claim other-name: %', r; END IF;
    SELECT item_id INTO v_item FROM discordsh.vanity_holder('mc');
    PERFORM wallet.service_create_listing_with_item(
        v_buyer, v_item, 1, 'khash', 500, NULL, NOW() + INTERVAL '2 days', gen_random_uuid());
    SELECT id INTO v_market FROM wallet.listing WHERE item_id = v_item AND status = 'active';
    UPDATE wallet.listing SET created_at = NOW() - INTERVAL '2 hours', expires_at = NOW() - INTERVAL '1 minute'
     WHERE id = v_market;
    UPDATE discordsh.vanities SET paid_until = NOW() - INTERVAL '38 days' WHERE name IN ('mc', 'other-name');
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF r.released <> 1 OR r.skipped < 1 THEN RAISE EXCEPTION 'fail: sweep past a closing sale: %', r; END IF;
    IF discordsh.vanity_taken('other-name') THEN RAISE EXCEPTION 'fail: other-name not released'; END IF;
    IF NOT discordsh.vanity_taken('mc') THEN RAISE EXCEPTION 'fail: mc released mid-sale'; END IF;
    PERFORM wallet.service_expire_listings();
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF r.released <> 1 THEN RAISE EXCEPTION 'fail: mc not released once its sale closed: %', r; END IF;
    IF discordsh.vanity_taken('mc') OR NOT (SELECT available FROM discordsh.service_vanity_check('mc')) THEN
        RAISE EXCEPTION 'fail: released name not free';
    END IF;

    -- A live item with no name row keeps the name taken, and the sweep ends it.
    PERFORM discordsh.vanity_mint(v_buyer, 'orphan', '{}');
    SELECT * INTO r FROM discordsh.service_vanity_check('orphan');
    IF r.available THEN RAISE EXCEPTION 'fail: an orphaned name read as free'; END IF;
    SELECT * INTO r FROM discordsh.service_vanity_sweep();
    IF discordsh.vanity_taken('orphan') THEN RAISE EXCEPTION 'fail: orphan item not consumed: %', r; END IF;

    -- Staff: reclaim refunds paid unused rent and reserves; granted time is never refunded.
    SELECT * INTO r FROM discordsh.service_vanity_claim('d9000000-0000-4000-8000-000000000001', 'acme-co');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: claim acme-co: %', r; END IF;
    SELECT * INTO r FROM discordsh.service_staff_vanity_reclaim('d9000000-0000-4000-8000-000000000001', 'acme-co', 'not staff');
    IF r.success THEN RAISE EXCEPTION 'fail: a non-moderator reclaimed'; END IF;
    INSERT INTO staff.members (user_id, permissions) VALUES ('d9000000-0000-4000-8000-000000000009', 2);
    SELECT credits INTO v_before FROM wallet.balance WHERE account_id = v_seller;
    SELECT * INTO r FROM discordsh.service_staff_vanity_reclaim('d9000000-0000-4000-8000-000000000009', 'acme-co', 'trademark claim');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: reclaim: %', r; END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_seller) NOT BETWEEN v_before + 99 AND v_before + 100 THEN
        RAISE EXCEPTION 'fail: reclaim refund';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.vanity_reserved WHERE name = 'acme-co') THEN
        RAISE EXCEPTION 'fail: reclaimed name not reserved';
    END IF;

    SELECT * INTO r FROM discordsh.service_staff_vanity_grant('d9000000-0000-4000-8000-000000000009', 'kbve',
        'd9000000-0000-4000-8000-000000000001', 120, '940000000000000001');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: grant: %', r; END IF;
    IF (SELECT listing_id FROM discordsh.service_vanity_resolve('kbve')) <> '940000000000000001' THEN
        RAISE EXCEPTION 'fail: granted name does not resolve';
    END IF;
    -- One paid month on top of ten free years: only that month comes back.
    PERFORM discordsh.service_vanity_renew('d9000000-0000-4000-8000-000000000001', 'kbve', 1);
    SELECT credits INTO v_before FROM wallet.balance WHERE account_id = v_seller;
    SELECT * INTO r FROM discordsh.service_staff_vanity_reclaim('d9000000-0000-4000-8000-000000000009', 'kbve', 'test reclaim', false);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: reclaim granted: %', r; END IF;
    IF (SELECT credits FROM wallet.balance WHERE account_id = v_seller) NOT BETWEEN v_before + 99 AND v_before + 100 THEN
        RAISE EXCEPTION 'fail: granted time was refunded: % -> %', v_before,
            (SELECT credits FROM wallet.balance WHERE account_id = v_seller);
    END IF;

    SELECT * INTO r FROM discordsh.service_staff_vanity_grant('d9000000-0000-4000-8000-000000000009', 'ghost',
        'd9000000-0000-4000-8000-0000000000ff', 1);
    IF r.success OR r.message <> 'No such user.' THEN RAISE EXCEPTION 'fail: grant to nobody: %', r; END IF;
    SELECT count(*) INTO n FROM discordsh.moderation_log WHERE action = 'vanity'
        AND detail->>'name' IN ('acme-co', 'kbve');
    IF n <> 3 THEN RAISE EXCEPTION 'fail: moderation log has % vanity rows', n; END IF;

    IF EXISTS (SELECT 1 FROM discordsh.vanities) THEN
        RAISE EXCEPTION 'fail: names left behind: %', (SELECT array_agg(name) FROM discordsh.vanities);
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('discordsh.vanities') IS NOT NULL OR to_regclass('discordsh.vanity_reserved') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: vanity tables survived rollback';
    END IF;
    IF to_regclass('inventory.inventory_item_discordsh_vanity_uq') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: vanity index survived rollback';
    END IF;
    IF to_regprocedure('discordsh.service_vanity_claim(uuid, text, text)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: claim function survived rollback';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_trigger WHERE tgname IN ('discordsh_vanity_item_guard', 'discordsh_vanity_listing_guard')) THEN
        RAISE EXCEPTION 'fail: a vanity guard survived rollback';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.moderation_log WHERE action = 'vanity') THEN
        RAISE EXCEPTION 'fail: rollback dropped the staff log''s vanity rows';
    END IF;
END;
$$;

DELETE FROM discordsh.moderation_log WHERE action = 'vanity'
    AND detail->>'name' IN ('acme-co', 'kbve', 'ghost');
DELETE FROM staff.members WHERE user_id = 'd9000000-0000-4000-8000-000000000009';
