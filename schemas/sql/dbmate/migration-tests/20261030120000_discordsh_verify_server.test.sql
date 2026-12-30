-- Companion test fixtures for 20261030120000_discordsh_verify_server.
-- Run via: ./test-migration.sh 20261030120000_discordsh_verify_server
--
-- The Discord account that owns the guild confirms it and takes it over
-- from an earlier claim; anyone else, or an account with no Discord, is
-- refused.

-- SEED

DELETE FROM discordsh.listings WHERE listing_id LIKE '9100000000000000%';

INSERT INTO auth.users (id) VALUES
    ('d6000000-0000-4000-8000-000000000001'),
    ('d6000000-0000-4000-8000-000000000002'),
    ('d6000000-0000-4000-8000-000000000003')
ON CONFLICT (id) DO NOTHING;

DELETE FROM auth.identities WHERE user_id IN (
    'd6000000-0000-4000-8000-000000000001',
    'd6000000-0000-4000-8000-000000000002');
INSERT INTO auth.identities (provider_id, user_id, identity_data, provider)
VALUES
    ('910000000000000901', 'd6000000-0000-4000-8000-000000000001',
     '{"sub": "910000000000000901"}', 'discord'),
    ('910000000000000902', 'd6000000-0000-4000-8000-000000000002',
     '{"sub": "910000000000000902"}', 'discord');

-- Claimed by user 2, who does not own the guild.
SELECT * FROM discordsh.service_submit_server(
    'd6000000-0000-4000-8000-000000000002', '910000000000000001',
    'Claimed Guild', 'Claimed by someone else', 'claimedguild');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.service_verify_server(
        '910000000000000001', 'd6000000-0000-4000-8000-000000000002', '910000000000000901');
    IF r.success THEN
        RAISE EXCEPTION 'fail: a claimant who does not own the guild verified it';
    END IF;

    SELECT * INTO r FROM discordsh.service_verify_server(
        '910000000000000001', 'd6000000-0000-4000-8000-000000000003', '910000000000000901');
    IF r.success OR r.message NOT LIKE 'Sign in with Discord%' THEN
        RAISE EXCEPTION 'fail: an account with no Discord identity: %', r;
    END IF;

    IF (SELECT status FROM discordsh.listings WHERE listing_id = '910000000000000001') <> 2 THEN
        RAISE EXCEPTION 'fail: a refused verify changed the listing';
    END IF;

    SELECT * INTO r FROM discordsh.service_verify_server(
        '910000000000000001', 'd6000000-0000-4000-8000-000000000001', '910000000000000901', 1234);
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: the guild owner was refused: %', r.message;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM discordsh.listings l
          JOIN discordsh.servers s ON s.server_id = l.listing_id
         WHERE l.listing_id = '910000000000000001'
           AND l.owner_id = 'd6000000-0000-4000-8000-000000000001'
           AND l.status = 1 AND l.verified_at IS NOT NULL
           AND s.member_count = 1234) THEN
        RAISE EXCEPTION 'fail: the owner did not take the listing over and set it live';
    END IF;

    IF NOT discordsh.verify_guild_owner('910000000000000001', 'd6000000-0000-4000-8000-000000000001')
       OR discordsh.verify_guild_owner('910000000000000001', 'd6000000-0000-4000-8000-000000000002') THEN
        RAISE EXCEPTION 'fail: the vault does not follow the confirmed owner';
    END IF;

    UPDATE discordsh.listings SET status = 4 WHERE listing_id = '910000000000000001';
    SELECT * INTO r FROM discordsh.service_verify_server(
        '910000000000000001', 'd6000000-0000-4000-8000-000000000001', '910000000000000901');
    IF r.success THEN
        RAISE EXCEPTION 'fail: a banned listing verified';
    END IF;

    IF has_function_privilege('authenticated',
         'discordsh.service_verify_server(text, uuid, text, bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated can call service_verify_server';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('discordsh.service_verify_server(text, uuid, text, bigint)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: rollback left service_verify_server';
    END IF;
END;
$$;

DELETE FROM discordsh.listings WHERE listing_id LIKE '9100000000000000%';
DELETE FROM auth.identities WHERE user_id IN (
    'd6000000-0000-4000-8000-000000000001',
    'd6000000-0000-4000-8000-000000000002');
