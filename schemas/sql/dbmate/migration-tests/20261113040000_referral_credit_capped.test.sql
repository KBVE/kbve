-- Companion test fixtures for 20261113040000_referral_credit_capped.
-- Run via: ./test-migration.sh 20261113040000_referral_credit_capped
--
-- One network credits a referrer once per window across every target, and a
-- referrer is credited at most max_credited_per_referrer_per_day times a day.
-- wallet.ledger is append-only, so the test user and its account outlive a
-- run; balances are asserted as deltas.

-- SEED

INSERT INTO auth.users (id) VALUES ('bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1')
ON CONFLICT (id) DO NOTHING;

DELETE FROM referral.click
 WHERE referrer_id = 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1';
DELETE FROM referral.user_target
 WHERE user_id = 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1';

INSERT INTO referral.user_target (user_id, target_slug, is_default) VALUES
    ('bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1', 'rareicon', TRUE),
    ('bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1', 'mc', FALSE);

UPDATE referral.reward_policy SET credits_per_click = 10 WHERE id = 1;

-- ASSERT_AFTER_UP

DO $$
DECLARE cap INTEGER;
BEGIN
    SELECT max_credited_per_referrer_per_day INTO cap
      FROM referral.reward_policy WHERE id = 1;
    IF cap IS DISTINCT FROM 20 THEN
        RAISE EXCEPTION 'fail: expected a daily cap of 20, got %', cap;
    END IF;
    BEGIN
        UPDATE referral.reward_policy
           SET max_credited_per_referrer_per_day = -1 WHERE id = 1;
        RAISE EXCEPTION 'fail: a negative cap should have been rejected';
    EXCEPTION WHEN check_violation THEN
        -- expected
    END;
    IF to_regclass('referral.click_dedup_idx') IS NOT NULL
       OR to_regclass('referral.click_subnet_dedup_idx') IS NULL
       OR to_regclass('referral.click_referrer_credited_at_idx') IS NULL THEN
        RAISE EXCEPTION 'fail: dedup indexes not swapped';
    END IF;
END $$;

-- Two addresses in one subnet credit once, even through another target.
DO $$
DECLARE
    u   UUID  := 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1';
    sn  BYTEA := decode(repeat('a1', 32), 'hex');
    r1  RECORD;
    r2  RECORD;
    r3  RECORD;
    bal_before BIGINT;
    bal_after  BIGINT;
BEGIN
    DELETE FROM referral.click WHERE referrer_id = u;
    SELECT coalesce(max(b.credits), 0) INTO bal_before
      FROM wallet.balance b JOIN wallet.account a ON a.id = b.account_id
     WHERE a.user_id = u AND a.kind = 'user';

    SELECT * INTO r1 FROM referral.record_click(
        u, 'rareicon', decode(repeat('01', 32), 'hex'), sn, 'UA/1.0', NULL, NULL);
    SELECT * INTO r2 FROM referral.record_click(
        u, 'rareicon', decode(repeat('02', 32), 'hex'), sn, 'UA/1.0', NULL, NULL);
    SELECT * INTO r3 FROM referral.record_click(
        u, 'mc', decode(repeat('03', 32), 'hex'), sn, 'UA/1.0', NULL, NULL);

    IF NOT (r1.qualified AND r1.credited AND r1.ledger_id IS NOT NULL) THEN
        RAISE EXCEPTION 'fail: first click from a subnet should credit';
    END IF;
    IF r2.qualified OR r2.credited OR r2.ledger_id IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a second address in the subnet should not credit';
    END IF;
    IF r3.qualified OR r3.credited THEN
        RAISE EXCEPTION 'fail: another target from the subnet should not credit';
    END IF;
    IF r3.target_url IS DISTINCT FROM 'https://kbve.com/mc/' THEN
        RAISE EXCEPTION 'fail: a deduped click should still resolve its target, got %',
                        r3.target_url;
    END IF;

    SELECT b.credits INTO bal_after
      FROM wallet.balance b JOIN wallet.account a ON a.id = b.account_id
     WHERE a.user_id = u AND a.kind = 'user';
    IF bal_after - bal_before <> 10 THEN
        RAISE EXCEPTION 'fail: expected +10 credits, got %', bal_after - bal_before;
    END IF;
END $$;

-- Under a cap of N, N+1 fresh subnets credit N; the last still logs as
-- qualified.
DO $$
DECLARE
    u   UUID := 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1';
    r   RECORD;
    i   INTEGER;
    n_credited INTEGER := 0;
    bal_before BIGINT;
    bal_after  BIGINT;
BEGIN
    DELETE FROM referral.click WHERE referrer_id = u;
    UPDATE referral.reward_policy
       SET max_credited_per_referrer_per_day = 3 WHERE id = 1;
    SELECT b.credits INTO bal_before
      FROM wallet.balance b JOIN wallet.account a ON a.id = b.account_id
     WHERE a.user_id = u AND a.kind = 'user';

    FOR i IN 1..4 LOOP
        SELECT * INTO r FROM referral.record_click(
            u, 'rareicon',
            decode(repeat(lpad(to_hex(16 + i), 2, '0'), 32), 'hex'),
            decode(repeat(lpad(to_hex(32 + i), 2, '0'), 32), 'hex'),
            'UA/1.0', NULL, NULL);
        IF NOT r.qualified THEN
            RAISE EXCEPTION 'fail: fresh subnet % should qualify', i;
        END IF;
        IF r.credited THEN
            n_credited := n_credited + 1;
        END IF;
        IF i = 4 AND (r.credited OR r.ledger_id IS NOT NULL) THEN
            RAISE EXCEPTION 'fail: the click past the cap should not credit';
        END IF;
    END LOOP;

    IF n_credited <> 3 THEN
        RAISE EXCEPTION 'fail: expected 3 credited under a cap of 3, got %', n_credited;
    END IF;
    SELECT b.credits INTO bal_after
      FROM wallet.balance b JOIN wallet.account a ON a.id = b.account_id
     WHERE a.user_id = u AND a.kind = 'user';
    IF bal_after - bal_before <> 30 THEN
        RAISE EXCEPTION 'fail: expected +30 credits, got %', bal_after - bal_before;
    END IF;

    UPDATE referral.reward_policy
       SET max_credited_per_referrer_per_day = 0 WHERE id = 1;
    SELECT * INTO r FROM referral.record_click(
        u, 'rareicon', decode(repeat('7f', 32), 'hex'),
        decode(repeat('7e', 32), 'hex'), 'UA/1.0', NULL, NULL);
    IF r.credited THEN
        RAISE EXCEPTION 'fail: a cap of 0 should credit nothing';
    END IF;

    UPDATE referral.reward_policy
       SET max_credited_per_referrer_per_day = 20 WHERE id = 1;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM information_schema.columns
         WHERE table_schema = 'referral'
           AND table_name   = 'reward_policy'
           AND column_name  = 'max_credited_per_referrer_per_day'
    ) THEN
        RAISE EXCEPTION 'fail: daily cap column should be gone after down';
    END IF;
    IF to_regclass('referral.click_dedup_idx') IS NULL
       OR to_regclass('referral.click_subnet_dedup_idx') IS NOT NULL
       OR to_regclass('referral.click_referrer_credited_at_idx') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: dedup indexes not restored';
    END IF;
END $$;

-- The old per-address dedup is back: a second address in one subnet credits.
DO $$
DECLARE
    u   UUID  := 'bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbc1';
    sn  BYTEA := decode(repeat('b1', 32), 'hex');
    r1  RECORD;
    r2  RECORD;
BEGIN
    DELETE FROM referral.click WHERE referrer_id = u;
    SELECT * INTO r1 FROM referral.record_click(
        u, 'rareicon', decode(repeat('04', 32), 'hex'), sn, 'UA/1.0', NULL, NULL);
    SELECT * INTO r2 FROM referral.record_click(
        u, 'rareicon', decode(repeat('05', 32), 'hex'), sn, 'UA/1.0', NULL, NULL);
    IF NOT (r1.credited AND r2.credited) THEN
        RAISE EXCEPTION 'fail: the restored function should dedup per address only';
    END IF;
    DELETE FROM referral.click WHERE referrer_id = u;
END $$;
