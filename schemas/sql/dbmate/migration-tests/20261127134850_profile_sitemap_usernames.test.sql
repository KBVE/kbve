-- Companion test fixtures for 20261127134850_profile_sitemap_usernames.
-- Run via: ./test-migration.sh 20261127134850_profile_sitemap_usernames

-- SEED

INSERT INTO auth.users (id)
VALUES
    ('a8000000-0000-4000-8000-000000000001'),
    ('a8000000-0000-4000-8000-000000000002'),
    ('a8000000-0000-4000-8000-000000000003'),
    ('a8000000-0000-4000-8000-000000000004'),
    ('a8000000-0000-4000-8000-000000000005'),
    ('a8000000-0000-4000-8000-000000000006'),
    ('a8000000-0000-4000-8000-000000000007'),
    ('a8000000-0000-4000-8000-000000000008'),
    ('a8000000-0000-4000-8000-000000000009'),
    ('a8000000-0000-4000-8000-00000000000a')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES
    ('a8000000-0000-4000-8000-000000000001', 'smbio'),
    ('a8000000-0000-4000-8000-000000000002', 'smlinks'),
    ('a8000000-0000-4000-8000-000000000003', 'smforum'),
    ('a8000000-0000-4000-8000-000000000004', 'smgame'),
    ('a8000000-0000-4000-8000-000000000005', 'smbanned'),
    ('a8000000-0000-4000-8000-000000000006', 'smcolours'),
    ('a8000000-0000-4000-8000-000000000007', 'smnothing'),
    ('a8000000-0000-4000-8000-000000000008', 'smstatus'),
    ('a8000000-0000-4000-8000-000000000009', 'smbanner'),
    ('a8000000-0000-4000-8000-00000000000a', 'smbanover')
ON CONFLICT DO NOTHING;

SELECT profile.service_set_appearance('a8000000-0000-4000-8000-000000000001', NULL, 'Builds games', NULL, NULL, NULL, NULL);
SELECT profile.service_set_appearance('a8000000-0000-4000-8000-000000000002', NULL, NULL, NULL, NULL, NULL, '[{"kind":"github","handle":"kbve"}]');
SELECT profile.service_set_appearance('a8000000-0000-4000-8000-000000000006', NULL, NULL, NULL, '#3a7bd5', NULL, NULL);
SELECT profile.service_set_appearance('a8000000-0000-4000-8000-000000000005', NULL, 'Banned bio', NULL, NULL, NULL, NULL);
SELECT profile.service_set_appearance('a8000000-0000-4000-8000-000000000008', NULL, NULL, 'Streaming', NULL, NULL, NULL);
SELECT profile.service_set_appearance('a8000000-0000-4000-8000-000000000009', '1594671581654-cc7ed83167bb', NULL, NULL, NULL, NULL, NULL);

INSERT INTO forum.forum_user_profiles (user_id, post_count, last_active_at)
VALUES ('a8000000-0000-4000-8000-000000000003', 2, now() + interval '1 day')
ON CONFLICT (user_id) DO UPDATE SET last_active_at = EXCLUDED.last_active_at;
INSERT INTO forum.forum_user_profiles (user_id, is_banned, ban_reason)
VALUES ('a8000000-0000-4000-8000-000000000005', true, 'test')
ON CONFLICT (user_id) DO NOTHING;
INSERT INTO forum.forum_user_profiles (user_id, is_banned, ban_reason, ban_expires_at, joined_forum_at)
VALUES ('a8000000-0000-4000-8000-00000000000a', true, 'served', now() - interval '1 day', now() - interval '30 days')
ON CONFLICT (user_id) DO NOTHING;

INSERT INTO rentearth."character" (user_id, slot, first_name)
VALUES ('a8000000-0000-4000-8000-000000000004', 0, 'Delta')
ON CONFLICT DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    got text[];
BEGIN
    SELECT array_agg(username ORDER BY username) INTO got
      FROM profile.service_sitemap_usernames()
     WHERE username LIKE 'sm%';
    IF got IS DISTINCT FROM ARRAY['smbanover', 'smbio', 'smforum', 'smgame', 'smlinks', 'smstatus'] THEN
        RAISE EXCEPTION 'fail: the sitemap lists %, not the members with something of their own', got;
    END IF;

    IF (SELECT username FROM profile.service_sitemap_usernames() WHERE username LIKE 'sm%' LIMIT 1) <> 'smforum' THEN
        RAISE EXCEPTION 'fail: the newest change does not come first';
    END IF;
    IF (SELECT lastmod FROM profile.service_sitemap_usernames() WHERE username = 'smgame')
       <> (SELECT created_at FROM rentearth."character" WHERE user_id = 'a8000000-0000-4000-8000-000000000004') THEN
        RAISE EXCEPTION 'fail: a character dates its page by when it was made';
    END IF;
    UPDATE rentearth."character" SET level = level WHERE user_id = 'a8000000-0000-4000-8000-000000000004';
    IF (SELECT lastmod FROM profile.service_sitemap_usernames() WHERE username = 'smgame')
       <> (SELECT created_at FROM rentearth."character" WHERE user_id = 'a8000000-0000-4000-8000-000000000004') THEN
        RAISE EXCEPTION 'fail: playing the game moved the page lastmod';
    END IF;
    IF EXISTS (SELECT 1 FROM profile.service_sitemap_usernames() WHERE lastmod IS NULL) THEN
        RAISE EXCEPTION 'fail: a listed profile has no lastmod';
    END IF;

    IF (SELECT count(*) FROM profile.service_sitemap_usernames(1)) <> 1
       OR (SELECT count(*) FROM profile.service_sitemap_usernames(0)) <> 0
       OR (SELECT count(*) FROM profile.service_sitemap_usernames(-5)) <> 0 THEN
        RAISE EXCEPTION 'fail: the limit is not honoured';
    END IF;
    IF (SELECT count(*) FROM profile.service_sitemap_usernames(NULL)) < 4 THEN
        RAISE EXCEPTION 'fail: a null limit lists nothing';
    END IF;
END $$;

DO $$
BEGIN
    IF has_function_privilege('anon', 'profile.service_sitemap_usernames(integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: anon can list usernames';
    END IF;
END $$;

DO $$
BEGIN
    SET LOCAL ROLE authenticated;
    PERFORM profile.service_sitemap_usernames();
    RAISE EXCEPTION 'fail: authenticated can list usernames';
EXCEPTION WHEN insufficient_privilege THEN
    NULL;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('profile.service_sitemap_usernames(integer)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the function outlived its rollback';
    END IF;
    IF (SELECT count(*) FROM profile.username
         WHERE user_id::text LIKE 'a8000000-0000-4000-8000-0000000000%') <> 10 THEN
        RAISE EXCEPTION 'fail: rollback touched usernames';
    END IF;
END $$;
