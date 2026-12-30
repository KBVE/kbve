-- Companion test fixtures for 20261218204843_discordsh_transfer_and_review_fixes.
-- Run via: ./test-migration.sh 20261218204843_discordsh_transfer_and_review_fixes
--
-- After up: a server taken over by another account leaves no guild token or
-- Vault secret behind and refunds the old owner's ads that have not started,
-- while the same owner verifying again keeps both; a hidden review stays
-- hidden past a delete; a second active token is refused in words; a bot is
-- edited only by its owner.

-- SEED

DROP TABLE IF EXISTS public.__dsh_395_fixture;
CREATE TABLE public.__dsh_395_fixture (k TEXT PRIMARY KEY, v TEXT NOT NULL);
INSERT INTO public.__dsh_395_fixture (k, v)
SELECT k, CASE WHEN k LIKE 'user_%' THEN gen_random_uuid()::text
               WHEN k LIKE 'invite_%' THEN 'fx' || substr(md5(random()::text), 1, 10)
               ELSE '914' || lpad((floor(random() * 1e15))::bigint::text, 15, '0') END
  FROM unnest(ARRAY['user_old', 'user_new', 'user_voter', 'guild_up', 'guild_down', 'bot',
                    'discord_old', 'discord_new', 'invite_up', 'invite_down']) k;

INSERT INTO auth.users (id) SELECT v::uuid FROM public.__dsh_395_fixture WHERE k LIKE 'user_%';
INSERT INTO auth.identities (provider_id, user_id, identity_data, provider)
SELECT d.v, u.v::uuid, jsonb_build_object('sub', d.v), 'discord'
  FROM public.__dsh_395_fixture d
  JOIN public.__dsh_395_fixture u ON u.k = replace(d.k, 'discord_', 'user_')
 WHERE d.k LIKE 'discord_%';

CREATE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__dsh_395_fixture WHERE k = p_k $$;

DO $$
DECLARE
    g TEXT;
    r RECORD;
BEGIN
    PERFORM set_config('request.jwt.claim.role', 'service_role', true);
    FOREACH g IN ARRAY ARRAY['up', 'down'] LOOP
        PERFORM discordsh.service_submit_server(pg_temp.fx('user_old')::uuid, pg_temp.fx('guild_' || g),
            'Guild ' || g, 'A guild', pg_temp.fx('invite_' || g), p_categories => '{1}');
        PERFORM discordsh.service_verify_server(pg_temp.fx('guild_' || g), pg_temp.fx('user_old')::uuid, pg_temp.fx('discord_old'));
        SELECT * INTO r FROM discordsh.service_set_guild_token(pg_temp.fx('user_old')::uuid,
            pg_temp.fx('guild_' || g), 'github', 'default', 'old-owner-secret');
        IF NOT r.success THEN RAISE EXCEPTION 'fail: seed token: %', r.message; END IF;
    END LOOP;
    PERFORM discordsh.service_cast_vote(pg_temp.fx('guild_up'), pg_temp.fx('user_voter')::uuid);
    PERFORM discordsh.service_put_review(pg_temp.fx('user_voter')::uuid, pg_temp.fx('guild_up'), 1::SMALLINT, 'Abuse');
END;
$$;

-- ASSERT_AFTER_UP

CREATE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__dsh_395_fixture WHERE k = p_k $$;

DO $$
DECLARE
    v_old   UUID := pg_temp.fx('user_old')::uuid;
    v_new   UUID := pg_temp.fx('user_new')::uuid;
    v_voter UUID := pg_temp.fx('user_voter')::uuid;
    v_guild TEXT := pg_temp.fx('guild_up');
    v_acct  UUID := wallet.ensure_user_account(pg_temp.fx('user_old')::uuid);
    v_bal   BIGINT;
    v_next  TEXT;
    v_now   TEXT;
    r       RECORD;
BEGIN
    PERFORM set_config('request.jwt.claim.role', 'service_role', true);

    -- A second active token for a service is refused, and leaves no secret.
    SELECT * INTO r FROM discordsh.service_set_guild_token(v_old, v_guild, 'github', 'second', 'another-secret');
    IF r.success OR r.message NOT LIKE 'This service already%' THEN RAISE EXCEPTION 'fail: second token: %', r; END IF;
    IF EXISTS (SELECT 1 FROM vault.secrets WHERE name = format('guild/%s/tokens/github/second', v_guild)) THEN
        RAISE EXCEPTION 'fail: a refused token left its secret';
    END IF;
    SELECT * INTO r FROM discordsh.service_set_guild_token(v_old, v_guild, 'github', 'default', 'rotated-secret');
    IF NOT r.success OR discordsh.bot_get_guild_token(v_guild, 'github') <> 'rotated-secret' THEN
        RAISE EXCEPTION 'fail: rotating the token: %', r;
    END IF;
    INSERT INTO discordsh.guild_tokens (server_id, token_name, service, vault_key, is_active)
    VALUES (v_guild, 'spare', 'github', 'none', false) RETURNING id INTO r;
    SELECT * INTO r FROM discordsh.service_toggle_guild_token_status(v_old, v_guild, r.id, true);
    IF r.success OR r.message NOT LIKE 'This service already%' THEN RAISE EXCEPTION 'fail: toggle: %', r; END IF;

    -- One ad not started, one running.
    PERFORM wallet.service_credit(v_acct, 'credits', 1000, 'admin', 'ad test', NULL, NULL, gen_random_uuid());
    UPDATE discordsh.ad_slots SET active = true WHERE category = 1;
    SELECT * INTO r FROM discordsh.service_ad_book(v_old, v_guild, 'category', 1::SMALLINT, discordsh.ad_this_week() + 14, 1, 'h', 'b');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: booking: %', r.message; END IF;
    v_next := r.booking_id;
    INSERT INTO discordsh.ad_bookings (slot_id, listing_id, buyer_id, first_week, last_week, headline, blurb, credits_paid, status)
    SELECT slot_id, v_guild, v_old, discordsh.ad_this_week(), discordsh.ad_this_week(), 'h', 'b', 300, 'approved'
      FROM discordsh.ad_slots WHERE category = 1
    RETURNING booking_id INTO v_now;

    -- The same owner verifying again loses nothing.
    PERFORM discordsh.service_verify_server(v_guild, v_old, pg_temp.fx('discord_old'));
    IF discordsh.bot_get_guild_token(v_guild, 'github') IS DISTINCT FROM 'rotated-secret'
       OR (SELECT status FROM discordsh.ad_bookings WHERE booking_id = v_next) <> 'pending' THEN
        RAISE EXCEPTION 'fail: a re-verify by the same owner dropped a token or an ad';
    END IF;

    -- A new owner inherits neither.
    SELECT * INTO r FROM discordsh.service_verify_server(v_guild, v_new, pg_temp.fx('discord_new'));
    IF NOT r.success THEN RAISE EXCEPTION 'fail: takeover: %', r.message; END IF;
    IF EXISTS (SELECT 1 FROM discordsh.guild_tokens WHERE server_id = v_guild)
       OR EXISTS (SELECT 1 FROM vault.secrets WHERE name LIKE format('guild/%s/%%', v_guild)) THEN
        RAISE EXCEPTION 'fail: the old owner''s token outlived the change of owner';
    END IF;
    IF (SELECT status FROM discordsh.ad_bookings WHERE booking_id = v_next) <> 'cancelled'
       OR EXISTS (SELECT 1 FROM discordsh.ad_booking_weeks WHERE booking_id = v_next)
       OR (SELECT status FROM discordsh.ad_bookings WHERE booking_id = v_now) <> 'approved' THEN
        RAISE EXCEPTION 'fail: the wrong ads were ended on a change of owner';
    END IF;
    SELECT credits INTO v_bal FROM wallet.balance WHERE account_id = v_acct;
    IF v_bal <> 1000 THEN RAISE EXCEPTION 'fail: the old owner has % credits, expected 1000', v_bal; END IF;

    -- A hidden review stays hidden past a delete and a rewrite.
    UPDATE discordsh.reviews SET status = 3 WHERE listing_id = v_guild AND user_id = v_voter;
    IF NOT discordsh.service_delete_review(v_voter, v_guild) THEN
        RAISE EXCEPTION 'fail: deleting a hidden review said nothing was there';
    END IF;
    IF (SELECT body FROM discordsh.reviews WHERE listing_id = v_guild AND user_id = v_voter) IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a deleted hidden review kept its text';
    END IF;
    PERFORM discordsh.service_put_review(v_voter, v_guild, 1::SMALLINT, 'Abuse again');
    IF EXISTS (SELECT 1 FROM discordsh.service_list_reviews(v_guild)) THEN
        RAISE EXCEPTION 'fail: a hidden review came back';
    END IF;
    UPDATE discordsh.reviews SET status = 1 WHERE listing_id = v_guild AND user_id = v_voter;
    IF NOT discordsh.service_delete_review(v_voter, v_guild) THEN
        RAISE EXCEPTION 'fail: a shown review was not deleted';
    END IF;
    IF EXISTS (SELECT 1 FROM discordsh.reviews WHERE listing_id = v_guild AND user_id = v_voter) THEN
        RAISE EXCEPTION 'fail: a deleted review that was shown left its row';
    END IF;
    IF discordsh.service_delete_review(v_voter, v_guild) THEN
        RAISE EXCEPTION 'fail: a review was deleted twice';
    END IF;

    -- A bot is edited by its owner, never by no one, and a server is not a bot.
    SELECT * INTO r FROM discordsh.service_put_bot(v_old, pg_temp.fx('bot'), 'Bot', 'A bot');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: put bot: %', r.message; END IF;
    SELECT * INTO r FROM discordsh.service_put_bot(v_old, pg_temp.fx('bot'), 'Renamed', 'A bot');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: an owner could not edit their bot: %', r.message; END IF;
    SELECT * INTO r FROM discordsh.service_put_bot(NULL, pg_temp.fx('bot'), 'Taken', 'A bot');
    IF r.success THEN RAISE EXCEPTION 'fail: a bot was edited for no one'; END IF;
    SELECT * INTO r FROM discordsh.service_put_bot(v_new, v_guild, 'Not a bot', 'A server');
    IF r.success THEN RAISE EXCEPTION 'fail: a server was edited as a bot'; END IF;

    DELETE FROM discordsh.ad_bookings WHERE buyer_id = v_old;
    UPDATE discordsh.ad_slots SET active = false;
END;
$$;

-- The new owner reaches the profile table on its own grants.
SET ROLE service_role;
SELECT * FROM discordsh.service_load_profile(1);
RESET ROLE;

-- ASSERT_AFTER_DOWN

CREATE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__dsh_395_fixture WHERE k = p_k $$;

DO $$
BEGIN
    PERFORM discordsh.service_verify_server(pg_temp.fx('guild_down'), pg_temp.fx('user_new')::uuid, pg_temp.fx('discord_new'));
    IF NOT EXISTS (SELECT 1 FROM discordsh.guild_tokens WHERE server_id = pg_temp.fx('guild_down')) THEN
        RAISE EXCEPTION 'fail: down still drops tokens on a change of owner';
    END IF;
    IF (SELECT pg_get_userbyid(proowner) FROM pg_proc
         WHERE oid = 'discordsh.service_load_profile(bigint)'::regprocedure) <> 'postgres' THEN
        RAISE EXCEPTION 'fail: down did not restore the owner of service_load_profile';
    END IF;
END;
$$;

DELETE FROM discordsh.listings WHERE listing_id IN (pg_temp.fx('guild_up'), pg_temp.fx('guild_down'), pg_temp.fx('bot'));
DROP TABLE public.__dsh_395_fixture;
