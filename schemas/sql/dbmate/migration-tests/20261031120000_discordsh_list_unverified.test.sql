-- Companion test fixtures for 20261031120000_discordsh_list_unverified.
-- Run via: ./test-migration.sh 20261031120000_discordsh_list_unverified
--
-- A pending server goes live; a new one is live on submit; a claimant
-- stops at five unverified; verifying still takes a claim over.

-- SEED

DELETE FROM discordsh.listings WHERE listing_id LIKE '9300000000000000%';

INSERT INTO auth.users (id) VALUES
    ('d8000000-0000-4000-8000-000000000001'),
    ('d8000000-0000-4000-8000-000000000002')
ON CONFLICT (id) DO NOTHING;

DELETE FROM auth.identities WHERE user_id = 'd8000000-0000-4000-8000-000000000002';
INSERT INTO auth.identities (provider_id, user_id, identity_data, provider)
VALUES ('930000000000000902', 'd8000000-0000-4000-8000-000000000002',
        '{"sub": "930000000000000902"}', 'discord');

SELECT * FROM discordsh.service_submit_server(
    'd8000000-0000-4000-8000-000000000001', '930000000000000001',
    'Old Pending', 'Was waiting on verify', 'oldpending');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    r RECORD;
    i INTEGER;
BEGIN
    IF (SELECT status FROM discordsh.listings WHERE listing_id = '930000000000000001') <> 1 THEN
        RAISE EXCEPTION 'fail: a pending server was not made live';
    END IF;

    SELECT * INTO r FROM discordsh.service_submit_server(
        'd8000000-0000-4000-8000-000000000001', '930000000000000002',
        'Fresh', 'Listed now', 'freshone');
    IF NOT r.success OR r.message <> 'Server listed.' THEN
        RAISE EXCEPTION 'fail: submit: %', r;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.service_list_listings()
                    WHERE listing_id = '930000000000000002' AND NOT verified) THEN
        RAISE EXCEPTION 'fail: a new server is not in the directory unverified';
    END IF;

    FOR i IN 3..5 LOOP
        SELECT * INTO r FROM discordsh.service_submit_server(
            'd8000000-0000-4000-8000-000000000001', '93000000000000000' || i,
            'Server ' || i, 'Listed', 'invite' || i);
        IF NOT r.success THEN RAISE EXCEPTION 'fail: submit %: %', i, r.message; END IF;
    END LOOP;
    SELECT * INTO r FROM discordsh.service_submit_server(
        'd8000000-0000-4000-8000-000000000001', '930000000000000006',
        'Sixth', 'One too many', 'invite6');
    IF r.success THEN RAISE EXCEPTION 'fail: a sixth unverified listing was accepted'; END IF;

    SELECT * INTO r FROM discordsh.service_verify_server(
        '930000000000000002', 'd8000000-0000-4000-8000-000000000002', '930000000000000902');
    IF NOT r.success OR (SELECT owner_id FROM discordsh.listings WHERE listing_id = '930000000000000002')
                        <> 'd8000000-0000-4000-8000-000000000002' THEN
        RAISE EXCEPTION 'fail: the real owner did not take the listing over';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.service_submit_server(
        'd8000000-0000-4000-8000-000000000002', '930000000000000007',
        'After Down', 'Pending again', 'invite7');
    IF (SELECT status FROM discordsh.listings WHERE listing_id = '930000000000000007') <> 2 THEN
        RAISE EXCEPTION 'fail: rollback did not restore pending submissions';
    END IF;
END;
$$;

DELETE FROM discordsh.listings WHERE listing_id LIKE '9300000000000000%';
DELETE FROM auth.identities WHERE user_id = 'd8000000-0000-4000-8000-000000000002';
