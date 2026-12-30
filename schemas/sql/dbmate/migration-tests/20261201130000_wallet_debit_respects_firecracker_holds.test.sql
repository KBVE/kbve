-- Companion test fixtures for 20261201130000_wallet_debit_respects_firecracker_holds.
-- Run via: ./test-migration.sh 20261201130000_wallet_debit_respects_firecracker_holds

-- SEED

GRANT USAGE ON SCHEMA auth TO anon, authenticated, service_role;

DROP TABLE IF EXISTS public.__fc_debit_hold_fixture;
CREATE TABLE public.__fc_debit_hold_fixture (
    user_id UUID PRIMARY KEY
);
INSERT INTO public.__fc_debit_hold_fixture (user_id) VALUES (gen_random_uuid());

INSERT INTO auth.users (id)
SELECT user_id FROM public.__fc_debit_hold_fixture;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_acc     UUID;
    v_settle  RECORD;
    v_credits BIGINT;
    v_khash   BIGINT;
BEGIN
    SELECT a.id INTO v_acc
      FROM wallet.account a
      JOIN public.__fc_debit_hold_fixture f ON f.user_id = a.user_id;
    IF v_acc IS NULL THEN
        RAISE EXCEPTION 'fail: fixture wallet account was not auto-provisioned';
    END IF;

    UPDATE wallet.balance SET credits = 1000, khash = 100 WHERE account_id = v_acc;
    PERFORM wallet.firecracker_place_hold(v_acc, 'fc-dbh-aaa', 400);
    PERFORM wallet.firecracker_place_hold(v_acc, 'fc-dbh-bbb', 300);

    BEGIN
        PERFORM wallet.service_debit(v_acc, 'credits', 301, 'admin',
            NULL, NULL, NULL, gen_random_uuid());
        RAISE EXCEPTION 'fail: a debit into held credits should have raised 53100';
    EXCEPTION
        WHEN insufficient_resources THEN
            NULL;
    END;

    PERFORM wallet.service_debit(v_acc, 'khash', 100, 'admin',
        NULL, NULL, NULL, gen_random_uuid());
    PERFORM wallet.service_debit(v_acc, 'credits', 300, 'admin',
        NULL, NULL, NULL, gen_random_uuid());

    SELECT credits, khash INTO v_credits, v_khash FROM wallet.balance WHERE account_id = v_acc;
    IF v_credits <> 700 OR v_khash <> 0 THEN
        RAISE EXCEPTION 'fail: expected credits=700 khash=0, got credits=% khash=%',
            v_credits, v_khash;
    END IF;

    SELECT * INTO v_settle FROM wallet.firecracker_settle(
        'fc-dbh-aaa', 400, gen_random_uuid(), NULL);
    IF v_settle.status <> 'settled' OR v_settle.debited_amount <> 400 THEN
        RAISE EXCEPTION 'fail: settle of a fully used hold got status=% debited=%',
            v_settle.status, v_settle.debited_amount;
    END IF;

    SELECT * INTO v_settle FROM wallet.firecracker_settle(
        'fc-dbh-bbb', 999, gen_random_uuid(), NULL);
    IF v_settle.status <> 'settled_capped' OR v_settle.debited_amount <> 300 THEN
        RAISE EXCEPTION 'fail: capped settle of the last hold got status=% debited=%',
            v_settle.status, v_settle.debited_amount;
    END IF;

    SELECT credits INTO v_credits FROM wallet.balance WHERE account_id = v_acc;
    IF v_credits <> 0 THEN
        RAISE EXCEPTION 'fail: expected credits=0 after both settles, got %', v_credits;
    END IF;
    IF EXISTS (SELECT 1 FROM wallet.firecracker_hold WHERE account_id = v_acc) THEN
        RAISE EXCEPTION 'fail: settled holds were not removed';
    END IF;

    UPDATE wallet.balance SET credits = 500 WHERE account_id = v_acc;
    PERFORM wallet.firecracker_place_hold(v_acc, 'fc-dbh-www', 400);
    PERFORM wallet.firecracker_update_watermark('fc-dbh-www', 250);

    IF wallet.firecracker_active_hold_total(v_acc) <> 400 THEN
        RAISE EXCEPTION 'fail: a watermarked hold should reserve its full amount, got %',
            wallet.firecracker_active_hold_total(v_acc);
    END IF;

    BEGIN
        PERFORM wallet.service_debit(v_acc, 'credits', 101, 'admin',
            NULL, NULL, NULL, gen_random_uuid());
        RAISE EXCEPTION 'fail: a debit into the watermarked part should have raised 53100';
    EXCEPTION
        WHEN insufficient_resources THEN
            NULL;
    END;

    BEGIN
        PERFORM wallet.firecracker_place_hold(v_acc, 'fc-dbh-xxx', 101);
        RAISE EXCEPTION 'fail: a hold over the watermarked part should have raised 53100';
    EXCEPTION
        WHEN insufficient_resources THEN
            NULL;
    END;

    PERFORM wallet.service_debit(v_acc, 'credits', 100, 'admin',
        NULL, NULL, NULL, gen_random_uuid());

    SELECT * INTO v_settle FROM wallet.firecracker_settle(
        'fc-dbh-www', 400, gen_random_uuid(), NULL);
    IF v_settle.status <> 'settled' OR v_settle.debited_amount <> 400 THEN
        RAISE EXCEPTION 'fail: settle of a watermarked hold got status=% debited=%',
            v_settle.status, v_settle.debited_amount;
    END IF;

    SELECT credits INTO v_credits FROM wallet.balance WHERE account_id = v_acc;
    IF v_credits <> 0 THEN
        RAISE EXCEPTION 'fail: expected credits=0 after the watermarked settle, got %', v_credits;
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_acc     UUID;
    v_credits BIGINT;
BEGIN
    SELECT a.id INTO v_acc
      FROM wallet.account a
      JOIN public.__fc_debit_hold_fixture f ON f.user_id = a.user_id;

    UPDATE wallet.balance SET credits = 1000 WHERE account_id = v_acc;
    PERFORM wallet.firecracker_place_hold(v_acc, 'fc-dbh-ccc', 600);

    PERFORM wallet.service_debit(v_acc, 'credits', 500, 'admin',
        NULL, NULL, NULL, gen_random_uuid());
    SELECT credits INTO v_credits FROM wallet.balance WHERE account_id = v_acc;
    IF v_credits <> 500 THEN
        RAISE EXCEPTION 'fail: the restored debit should ignore holds, got credits=%', v_credits;
    END IF;

    DELETE FROM wallet.firecracker_hold WHERE account_id = v_acc;
END;
$$;

DROP TABLE IF EXISTS public.__fc_debit_hold_fixture;
