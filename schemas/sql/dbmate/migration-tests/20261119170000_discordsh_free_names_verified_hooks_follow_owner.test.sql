-- Companion test fixtures for 20261119170000_discordsh_free_names_verified_hooks_follow_owner.
-- Run via: ./test-migration.sh 20261119170000_discordsh_free_names_verified_hooks_follow_owner
--
-- After up: a free name cannot be claimed for, or pointed at, an unverified
-- server, and verifying a server for a new owner drops the claimant's hook
-- while a re-verify by the same owner keeps it. After down: both holes are
-- back. Ids and names are random per run so reruns do not hit the caps.

-- SEED

DROP TABLE IF EXISTS public.__dsh_free_fixture;
CREATE TABLE public.__dsh_free_fixture (k TEXT PRIMARY KEY, v TEXT NOT NULL);
INSERT INTO public.__dsh_free_fixture (k, v)
SELECT k, CASE
        WHEN k LIKE 'user_%' THEN gen_random_uuid()::text
        WHEN k LIKE 'guild_%' OR k = 'discord_owner'
            THEN '913' || lpad((floor(random() * 1e15))::bigint::text, 15, '0')
        ELSE 'fx' || substr(md5(random()::text), 1, 10)
    END
  FROM unnest(ARRAY['user_squat', 'user_owner', 'user_late',
                    'guild_up', 'guild_down', 'guild_other', 'discord_owner',
                    'name_squat', 'name_owner', 'name_down', 'invite_up', 'invite_down', 'invite_other']) k;

INSERT INTO auth.users (id)
SELECT v::uuid FROM public.__dsh_free_fixture WHERE k LIKE 'user_%';

INSERT INTO auth.identities (provider_id, user_id, identity_data, provider)
SELECT d.v, u.v::uuid, jsonb_build_object('sub', d.v), 'discord'
  FROM public.__dsh_free_fixture d, public.__dsh_free_fixture u
 WHERE d.k = 'discord_owner' AND u.k = 'user_owner';

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__dsh_free_fixture WHERE k = p_k $$;

SELECT * FROM discordsh.service_submit_server(pg_temp.fx('user_squat')::uuid, pg_temp.fx('guild_up'),
    'Squatted Guild', 'Claimed by someone else', pg_temp.fx('invite_up'));
SELECT * FROM discordsh.service_submit_server(pg_temp.fx('user_late')::uuid, pg_temp.fx('guild_down'),
    'Down Guild', 'Claimed by someone else', pg_temp.fx('invite_down'));
SELECT * FROM discordsh.service_set_hook(pg_temp.fx('user_squat')::uuid, pg_temp.fx('guild_up'),
    'https://example.com/squatter');
SELECT * FROM discordsh.service_set_hook(pg_temp.fx('user_late')::uuid, pg_temp.fx('guild_down'),
    'https://example.com/squatter');

-- ASSERT_AFTER_UP

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__dsh_free_fixture WHERE k = p_k $$;

DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.service_vanity_claim(
        pg_temp.fx('user_squat')::uuid, pg_temp.fx('name_squat'), pg_temp.fx('guild_up'));
    IF r.success OR r.message NOT LIKE 'Verify that server%' THEN
        RAISE EXCEPTION 'fail: a free name was claimed for an unverified server: %', r;
    END IF;

    SELECT * INTO r FROM discordsh.service_verify_server(
        pg_temp.fx('guild_up'), pg_temp.fx('user_owner')::uuid, pg_temp.fx('discord_owner'));
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: the guild owner could not verify: %', r;
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.listing_hooks WHERE listing_id = pg_temp.fx('guild_up')) THEN
        RAISE EXCEPTION 'fail: the claimant''s hook outlived the change of owner';
    END IF;

    SELECT * INTO r FROM discordsh.service_vanity_claim(
        pg_temp.fx('user_owner')::uuid, pg_temp.fx('name_owner'), pg_temp.fx('guild_up'));
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: a free name was refused for a verified server: %', r;
    END IF;

    PERFORM discordsh.service_set_hook(pg_temp.fx('user_owner')::uuid, pg_temp.fx('guild_up'),
        'https://example.com/owner');
    SELECT * INTO r FROM discordsh.service_verify_server(
        pg_temp.fx('guild_up'), pg_temp.fx('user_owner')::uuid, pg_temp.fx('discord_owner'));
    IF NOT EXISTS (SELECT 1 FROM discordsh.listing_hooks
                    WHERE listing_id = pg_temp.fx('guild_up')
                      AND webhook_url = 'https://example.com/owner') THEN
        RAISE EXCEPTION 'fail: re-verifying by the same owner dropped their hook';
    END IF;

    PERFORM discordsh.service_submit_server(pg_temp.fx('user_owner')::uuid, pg_temp.fx('guild_other'),
        'Other Guild', 'Not verified', pg_temp.fx('invite_other'));
    SELECT * INTO r FROM discordsh.service_vanity_attach(
        pg_temp.fx('user_owner')::uuid, pg_temp.fx('name_owner'), pg_temp.fx('guild_other'));
    IF r.success OR r.message NOT LIKE 'Verify that server%' THEN
        RAISE EXCEPTION 'fail: a free name was pointed at an unverified server: %', r;
    END IF;
    IF (SELECT listing_id FROM discordsh.vanities WHERE name = pg_temp.fx('name_owner'))
       IS DISTINCT FROM pg_temp.fx('guild_up') THEN
        RAISE EXCEPTION 'fail: a refused attach moved the name';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__dsh_free_fixture WHERE k = p_k $$;

DO $$
DECLARE
    r RECORD;
BEGIN
    SELECT * INTO r FROM discordsh.service_vanity_claim(
        pg_temp.fx('user_late')::uuid, pg_temp.fx('name_down'), pg_temp.fx('guild_down'));
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: down still refuses a free name for an unverified server: %', r;
    END IF;

    SELECT * INTO r FROM discordsh.service_verify_server(
        pg_temp.fx('guild_down'), pg_temp.fx('user_owner')::uuid, pg_temp.fx('discord_owner'));
    IF NOT r.success THEN
        RAISE EXCEPTION 'fail: verify refused after down: %', r;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM discordsh.listing_hooks WHERE listing_id = pg_temp.fx('guild_down')) THEN
        RAISE EXCEPTION 'fail: down still drops the hook on a change of owner';
    END IF;
END;
$$;

DROP TABLE IF EXISTS public.__dsh_free_fixture;
