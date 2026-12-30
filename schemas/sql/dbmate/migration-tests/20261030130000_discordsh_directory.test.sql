-- Companion test fixtures for 20261030130000_discordsh_directory.
-- Run via: ./test-migration.sh 20261030130000_discordsh_directory
--
-- One live server with a vote, one NSFW server and one pending; then each
-- new path is walked once: search, filters, bump, stats, favorites,
-- reviews, reports and the staff queue, hooks, reminders, refresh, bots.

-- SEED

DELETE FROM discordsh.listings WHERE listing_id LIKE '9200000000000000%';
DELETE FROM staff.members WHERE user_id = 'd7000000-0000-4000-8000-000000000009';

INSERT INTO auth.users (id) VALUES
    ('d7000000-0000-4000-8000-000000000001'),
    ('d7000000-0000-4000-8000-000000000002'),
    ('d7000000-0000-4000-8000-000000000009')
ON CONFLICT (id) DO NOTHING;

DELETE FROM auth.identities WHERE user_id IN (
    'd7000000-0000-4000-8000-000000000001',
    'd7000000-0000-4000-8000-000000000002');
INSERT INTO auth.identities (provider_id, user_id, identity_data, provider)
VALUES
    ('920000000000000901', 'd7000000-0000-4000-8000-000000000001',
     '{"sub": "920000000000000901"}', 'discord'),
    ('920000000000000902', 'd7000000-0000-4000-8000-000000000002',
     '{"sub": "920000000000000902"}', 'discord');

SELECT * FROM discordsh.service_submit_server(
    'd7000000-0000-4000-8000-000000000001', '920000000000000001',
    'Anime Lounge', 'A place for anime fans', 'animelounge',
    NULL, NULL, NULL, '{2}', '{anime,slice-of-life}', 'anime-lounge');
SELECT * FROM discordsh.service_verify_server(
    '920000000000000001', 'd7000000-0000-4000-8000-000000000001', '920000000000000901', 500);

SELECT * FROM discordsh.service_submit_server(
    'd7000000-0000-4000-8000-000000000001', '920000000000000002',
    'After Dark', 'Adults only', 'afterdark',
    NULL, NULL, NULL, '{12}', '{}', NULL);
SELECT * FROM discordsh.service_verify_server(
    '920000000000000002', 'd7000000-0000-4000-8000-000000000001', '920000000000000901', 50);

SELECT * FROM discordsh.service_submit_server(
    'd7000000-0000-4000-8000-000000000001', '920000000000000003',
    'Pending Place', 'Not live yet', 'pendingplace');

SELECT * FROM discordsh.service_cast_vote('920000000000000001', 'd7000000-0000-4000-8000-000000000002');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    r RECORD;
    n INTEGER;
    v_review TEXT;
    v_secret TEXT;
BEGIN
    -- search: a prefix finds it, a miss does not, and syntax is inert
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_query => 'anim');
    IF n <> 1 THEN RAISE EXCEPTION 'fail: prefix search found % rows', n; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_query => 'slice');
    IF n <> 1 THEN RAISE EXCEPTION 'fail: a hyphenated tag word was not searchable'; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_query => 'zzzz');
    IF n <> 0 THEN RAISE EXCEPTION 'fail: a miss matched'; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_query => $q$a & ! | :* ' ($q$);
    IF n IS NULL THEN RAISE EXCEPTION 'fail: query syntax leaked'; END IF;

    -- nsfw stays out unless asked, and pending never shows
    SELECT count(*) INTO n FROM discordsh.service_list_listings()
     WHERE listing_id LIKE '9200000000000000%';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: default list had % of ours', n; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_nsfw => true)
     WHERE listing_id LIKE '9200000000000000%';
    IF n <> 2 THEN RAISE EXCEPTION 'fail: nsfw list had % of ours', n; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_tag => 'Anime');
    IF n <> 1 THEN RAISE EXCEPTION 'fail: tag filter'; END IF;

    -- the vote before the migration landed in its day
    IF (SELECT sum(votes) FROM discordsh.listing_stats_daily
         WHERE listing_id = '920000000000000001') <> 1 THEN
        RAISE EXCEPTION 'fail: votes were not backfilled into stats';
    END IF;

    -- bump: once, then the cooldown
    SELECT * INTO r FROM discordsh.service_bump_listing('920000000000000001', 'd7000000-0000-4000-8000-000000000002');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: first bump: %', r.message; END IF;
    SELECT * INTO r FROM discordsh.service_bump_listing('920000000000000001', 'd7000000-0000-4000-8000-000000000002');
    IF r.success THEN RAISE EXCEPTION 'fail: second bump inside 2h'; END IF;
    SELECT * INTO r FROM discordsh.service_bump_listing('920000000000000003', 'd7000000-0000-4000-8000-000000000002');
    IF r.success THEN RAISE EXCEPTION 'fail: bumped a pending listing'; END IF;

    -- views and joins, live only
    IF NOT discordsh.service_record_event('920000000000000001', 'view')
       OR discordsh.service_record_event('920000000000000003', 'view')
       OR discordsh.service_record_event('920000000000000001', 'vote') THEN
        RAISE EXCEPTION 'fail: record_event accepted the wrong thing';
    END IF;
    SELECT * INTO r FROM discordsh.service_listing_stats('d7000000-0000-4000-8000-000000000001', '920000000000000001');
    IF r.views <> 1 OR r.bumps <> 1 OR r.votes <> 1 THEN
        RAISE EXCEPTION 'fail: owner stats %', r;
    END IF;
    SELECT count(*) INTO n FROM discordsh.service_listing_stats('d7000000-0000-4000-8000-000000000002', '920000000000000001');
    IF n <> 0 THEN RAISE EXCEPTION 'fail: a stranger read the stats'; END IF;

    -- favorites
    SELECT * INTO r FROM discordsh.service_set_favorite('d7000000-0000-4000-8000-000000000002', '920000000000000001', true);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: favorite: %', r.message; END IF;

    -- reviews: voter yes, owner no, non-voter no
    SELECT * INTO r FROM discordsh.service_put_review('d7000000-0000-4000-8000-000000000002', '920000000000000001', 5::smallint, 'Great');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: voter review: %', r.message; END IF;
    v_review := r.review_id;
    SELECT * INTO r FROM discordsh.service_put_review('d7000000-0000-4000-8000-000000000001', '920000000000000001', 5::smallint, 'Mine');
    IF r.success THEN RAISE EXCEPTION 'fail: owner reviewed own listing'; END IF;
    SELECT * INTO r FROM discordsh.service_put_review('d7000000-0000-4000-8000-000000000009', '920000000000000001', 1::smallint, NULL);
    IF r.success THEN RAISE EXCEPTION 'fail: non-voter reviewed'; END IF;
    SELECT * INTO r FROM discordsh.service_put_review('d7000000-0000-4000-8000-000000000002', '920000000000000001', 9::smallint, NULL);
    IF r.success THEN RAISE EXCEPTION 'fail: rating 9 accepted'; END IF;
    SELECT * INTO r FROM discordsh.service_reply_review('d7000000-0000-4000-8000-000000000002', v_review, 'not mine');
    IF r.success THEN RAISE EXCEPTION 'fail: non-owner replied'; END IF;
    SELECT * INTO r FROM discordsh.service_reply_review('d7000000-0000-4000-8000-000000000001', v_review, 'Thanks!');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: owner reply: %', r.message; END IF;
    SELECT * INTO r FROM discordsh.service_list_reviews('920000000000000001');
    IF r.reply <> 'Thanks!' OR r.total_count <> 1 THEN RAISE EXCEPTION 'fail: list_reviews %', r; END IF;

    -- one listing page, by slug, carrying the viewer's rows
    SELECT * INTO r FROM discordsh.service_get_listing('anime-lounge', 'd7000000-0000-4000-8000-000000000002');
    IF r.listing_id IS NULL OR NOT r.favorited OR r.my_rating <> 5 OR r.rating_count <> 1
       OR r.my_vote_at IS NULL OR r.is_owner OR r.invite_code <> 'animelounge' THEN
        RAISE EXCEPTION 'fail: get_listing %', r;
    END IF;
    SELECT count(*) INTO n FROM discordsh.service_get_listing('920000000000000003', NULL);
    IF n <> 0 THEN RAISE EXCEPTION 'fail: pending listing shown to anyone'; END IF;
    SELECT count(*) INTO n FROM discordsh.service_get_listing('920000000000000003', 'd7000000-0000-4000-8000-000000000001');
    IF n <> 1 THEN RAISE EXCEPTION 'fail: pending listing hidden from its owner'; END IF;

    -- reports and staff
    SELECT * INTO r FROM discordsh.service_report_listing('d7000000-0000-4000-8000-000000000002', '920000000000000001', 1::smallint, 'spam');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: report: %', r.message; END IF;
    SELECT * INTO r FROM discordsh.service_report_listing('d7000000-0000-4000-8000-000000000002', '920000000000000001', 1::smallint, NULL);
    IF r.success THEN RAISE EXCEPTION 'fail: duplicate open report'; END IF;

    SELECT count(*) INTO n FROM discordsh.service_staff_queue('d7000000-0000-4000-8000-000000000002');
    IF n <> 0 THEN RAISE EXCEPTION 'fail: non-staff read the queue'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_set_status('d7000000-0000-4000-8000-000000000002', '920000000000000001', 4::smallint);
    IF r.success THEN RAISE EXCEPTION 'fail: non-staff banned a listing'; END IF;

    INSERT INTO staff.members (user_id, permissions) VALUES ('d7000000-0000-4000-8000-000000000009', 2);
    SELECT count(*) INTO n FROM discordsh.service_staff_queue('d7000000-0000-4000-8000-000000000009')
     WHERE listing_id = '920000000000000001' AND open_reports = 1;
    IF n <> 1 THEN RAISE EXCEPTION 'fail: staff queue missing the report'; END IF;

    -- hooks: a secret on first read, http refused, delivery row after
    SELECT h.secret INTO v_secret FROM discordsh.service_get_hook('d7000000-0000-4000-8000-000000000001', '920000000000000001') h;
    IF v_secret IS NULL OR length(v_secret) <> 64 THEN RAISE EXCEPTION 'fail: hook secret %', v_secret; END IF;
    SELECT count(*) INTO n FROM discordsh.service_get_hook('d7000000-0000-4000-8000-000000000002', '920000000000000001');
    IF n <> 0 THEN RAISE EXCEPTION 'fail: a stranger read the secret'; END IF;
    SELECT * INTO r FROM discordsh.service_set_hook('d7000000-0000-4000-8000-000000000001', '920000000000000001', 'http://example.com/hook');
    IF r.success THEN RAISE EXCEPTION 'fail: http webhook accepted'; END IF;
    SELECT * INTO r FROM discordsh.service_set_hook('d7000000-0000-4000-8000-000000000001', '920000000000000001', 'https://example.com/hook');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: https webhook: %', r.message; END IF;
    SELECT * INTO r FROM discordsh.service_vote_hook('920000000000000001', 'd7000000-0000-4000-8000-000000000002');
    IF r.webhook_url <> 'https://example.com/hook' OR r.secret <> v_secret OR r.voter_id <> '920000000000000902' THEN
        RAISE EXCEPTION 'fail: vote_hook %', r;
    END IF;
    PERFORM discordsh.service_hook_result('920000000000000001', 500::smallint);
    IF (SELECT failures FROM discordsh.listing_hooks WHERE listing_id = '920000000000000001') <> 1 THEN
        RAISE EXCEPTION 'fail: hook failure not counted';
    END IF;

    -- reminders: due 12h after the vote, once
    SELECT * INTO r FROM discordsh.service_set_reminder('d7000000-0000-4000-8000-000000000002', '920000000000000001', true);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: reminder: %', r.message; END IF;
    SELECT count(*) INTO n FROM discordsh.service_due_reminders() WHERE listing_id = '920000000000000001';
    IF n <> 0 THEN RAISE EXCEPTION 'fail: reminder due inside the cooldown'; END IF;
    SELECT * INTO r FROM discordsh.service_set_reminder('d7000000-0000-4000-8000-000000000009', '920000000000000001', true);
    IF r.success THEN RAISE EXCEPTION 'fail: reminder for an account with no Discord'; END IF;

    -- refresh: three dead reads drop it from the list; a new invite restores it
    PERFORM discordsh.service_refresh_server('920000000000000001', true, 'https://cdn.discordapp.com/icons/x/y.png', 600, 42);
    SELECT * INTO r FROM discordsh.service_get_listing('920000000000000001', NULL);
    IF r.member_count <> 600 OR r.presence_count <> 42 OR r.icon_url <> 'https://cdn.discordapp.com/icons/x/y.png' THEN
        RAISE EXCEPTION 'fail: refresh %', r;
    END IF;
    PERFORM discordsh.service_refresh_server('920000000000000001', false);
    PERFORM discordsh.service_refresh_server('920000000000000001', false);
    PERFORM discordsh.service_refresh_server('920000000000000001', false);
    SELECT count(*) INTO n FROM discordsh.service_list_listings() WHERE listing_id = '920000000000000001';
    IF n <> 0 THEN RAISE EXCEPTION 'fail: dead invite still listed'; END IF;
    UPDATE discordsh.servers SET invite_code = 'animelounge2' WHERE server_id = '920000000000000001';
    SELECT count(*) INTO n FROM discordsh.service_list_listings() WHERE listing_id = '920000000000000001';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: new invite did not restore the listing'; END IF;

    -- language
    SELECT * INTO r FROM discordsh.service_set_language('d7000000-0000-4000-8000-000000000001', '920000000000000001', 'EN');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: language: %', r.message; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_language => 'en');
    IF n < 1 THEN RAISE EXCEPTION 'fail: language filter'; END IF;
    SELECT * INTO r FROM discordsh.service_set_language('d7000000-0000-4000-8000-000000000001', '920000000000000001', 'english');
    IF r.success THEN RAISE EXCEPTION 'fail: a three-letter-plus language accepted'; END IF;

    -- bots: pending until staff, then listed as a bot; stats need the secret
    SELECT * INTO r FROM discordsh.service_put_bot(
        'd7000000-0000-4000-8000-000000000001', '920000000000000010', 'Helper Bot', 'Helps');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: put_bot: %', r.message; END IF;
    SELECT * INTO r FROM discordsh.service_put_bot(
        'd7000000-0000-4000-8000-000000000002', '920000000000000010', 'Stolen', 'Mine now');
    IF r.success THEN RAISE EXCEPTION 'fail: another user overwrote a bot'; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_kind => 'bot') WHERE listing_id = '920000000000000010';
    IF n <> 0 THEN RAISE EXCEPTION 'fail: pending bot listed'; END IF;
    SELECT count(*) INTO n FROM discordsh.service_staff_queue('d7000000-0000-4000-8000-000000000009')
     WHERE listing_id = '920000000000000010';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: pending bot not in the staff queue'; END IF;
    SELECT * INTO r FROM discordsh.service_staff_set_status('d7000000-0000-4000-8000-000000000009', '920000000000000010', 1::smallint);
    IF NOT r.success THEN RAISE EXCEPTION 'fail: staff approve: %', r.message; END IF;
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_kind => 'bot') WHERE listing_id = '920000000000000010';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: approved bot not listed'; END IF;
    SELECT h.secret INTO v_secret FROM discordsh.service_get_hook('d7000000-0000-4000-8000-000000000001', '920000000000000010') h;
    IF discordsh.service_post_bot_stats('920000000000000010', 'wrong', 10)
       OR NOT discordsh.service_post_bot_stats('920000000000000010', v_secret, 10, 1) THEN
        RAISE EXCEPTION 'fail: bot stats key check';
    END IF;

    -- staff ban resolves the report and is logged
    SELECT * INTO r FROM discordsh.service_staff_set_status('d7000000-0000-4000-8000-000000000009', '920000000000000001', 4::smallint, 'spam ring');
    IF NOT r.success THEN RAISE EXCEPTION 'fail: staff ban: %', r.message; END IF;
    IF EXISTS (SELECT 1 FROM discordsh.reports WHERE listing_id = '920000000000000001' AND resolved_at IS NULL)
       OR NOT EXISTS (SELECT 1 FROM discordsh.moderation_log WHERE listing_id = '920000000000000001' AND action = 'status') THEN
        RAISE EXCEPTION 'fail: ban did not resolve and log';
    END IF;
    SELECT * INTO r FROM discordsh.service_staff_feature('d7000000-0000-4000-8000-000000000009', '920000000000000002', NOW() + INTERVAL '1 day');
    SELECT count(*) INTO n FROM discordsh.service_list_listings(p_nsfw => true, p_featured => true)
     WHERE listing_id = '920000000000000002';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: featured filter'; END IF;

    IF has_function_privilege('authenticated',
         'discordsh.service_list_listings(text, integer, integer, text, smallint, text, text, text, boolean, boolean, date)', 'EXECUTE')
       OR has_table_privilege('authenticated', 'discordsh.listing_hooks', 'SELECT')
       OR has_table_privilege('anon', 'discordsh.reviews', 'SELECT') THEN
        RAISE EXCEPTION 'fail: a client role can reach the new objects';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('discordsh.reviews') IS NOT NULL
       OR to_regprocedure('discordsh.service_get_listing(text, uuid)') IS NOT NULL
       OR EXISTS (SELECT 1 FROM information_schema.columns
                   WHERE table_schema = 'discordsh' AND table_name = 'listings'
                     AND column_name IN ('search', 'language', 'featured_until')) THEN
        RAISE EXCEPTION 'fail: rollback left directory objects';
    END IF;
END;
$$;

DELETE FROM discordsh.listings WHERE listing_id LIKE '9200000000000000%';
DELETE FROM staff.members WHERE user_id = 'd7000000-0000-4000-8000-000000000009';
DELETE FROM auth.identities WHERE user_id IN (
    'd7000000-0000-4000-8000-000000000001',
    'd7000000-0000-4000-8000-000000000002');
