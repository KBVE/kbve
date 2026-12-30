-- Companion test fixtures for 20261119210000_forum_views_run_as_caller.
-- Run via: ./test-migration.sh 20261119210000_forum_views_run_as_caller
--
-- After up: anon sees a published thread's tags but not a draft's, a banned
-- user is missing from public_user_profiles, ban_reason stays unreadable, and
-- the service RPCs that read the view still see every thread. After down:
-- the views run as their owner again.

-- SEED
DROP TABLE IF EXISTS public.__forum_views_fixture;
CREATE TABLE public.__forum_views_fixture (role TEXT PRIMARY KEY, ref TEXT);
INSERT INTO public.__forum_views_fixture (role, ref) VALUES
    ('author', gen_random_uuid()::text),
    ('banned', gen_random_uuid()::text);
INSERT INTO auth.users (id) SELECT ref::uuid FROM public.__forum_views_fixture;

INSERT INTO forum.spaces (slug, name) VALUES ('test-views-caller', 'Views as caller')
ON CONFLICT (slug) DO NOTHING;

WITH t AS (
    INSERT INTO forum.threads (title, body, author_id, space_id, status)
    SELECT 'views ' || s, 'body',
           (SELECT ref::uuid FROM public.__forum_views_fixture WHERE role = 'author'),
           (SELECT id FROM forum.spaces WHERE slug = 'test-views-caller'),
           s::forum.thread_status
      FROM unnest(ARRAY['active', 'draft']) s
    RETURNING id, status
)
INSERT INTO public.__forum_views_fixture (role, ref)
SELECT 'thread_' || status::text, id FROM t;

INSERT INTO forum.tags (slug, name, created_by)
SELECT 'views-caller-tag', 'Views caller tag', ref::uuid FROM public.__forum_views_fixture WHERE role = 'author'
ON CONFLICT (slug) DO NOTHING;
INSERT INTO forum.thread_tags (thread_id, tag_id)
SELECT f.ref, (SELECT id FROM forum.tags WHERE slug = 'views-caller-tag')
  FROM public.__forum_views_fixture f WHERE f.role IN ('thread_active', 'thread_draft')
ON CONFLICT DO NOTHING;

INSERT INTO forum.forum_user_profiles (user_id, is_banned, ban_reason)
SELECT ref::uuid, role = 'banned', CASE WHEN role = 'banned' THEN 'test ban' END
  FROM public.__forum_views_fixture WHERE role IN ('author', 'banned')
ON CONFLICT (user_id) DO UPDATE SET is_banned = EXCLUDED.is_banned, ban_reason = EXCLUDED.ban_reason;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_active TEXT := (SELECT ref FROM public.__forum_views_fixture WHERE role = 'thread_active');
    v_draft  TEXT := (SELECT ref FROM public.__forum_views_fixture WHERE role = 'thread_draft');
    v_author UUID := (SELECT ref::uuid FROM public.__forum_views_fixture WHERE role = 'author');
    v_banned UUID := (SELECT ref::uuid FROM public.__forum_views_fixture WHERE role = 'banned');
    v_n INT;
BEGIN
    IF (SELECT count(*) FROM forum.thread_tags_resolved WHERE thread_id IN (v_active, v_draft)) <> 2 THEN
        RAISE EXCEPTION 'fail: the owner no longer sees both threads'' tags';
    END IF;

    EXECUTE 'SET LOCAL ROLE anon';
    SELECT count(*) INTO v_n FROM forum.thread_tags_resolved WHERE thread_id = v_active;
    IF v_n <> 1 THEN
        RAISE EXCEPTION 'fail: anon cannot see a published thread''s tags (%)', v_n;
    END IF;
    SELECT count(*) INTO v_n FROM forum.thread_tags_resolved WHERE thread_id = v_draft;
    IF v_n <> 0 THEN
        RAISE EXCEPTION 'fail: anon sees a draft''s tags';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM forum.public_user_profiles WHERE user_id = v_author) THEN
        RAISE EXCEPTION 'fail: anon cannot see a public profile';
    END IF;
    IF EXISTS (SELECT 1 FROM forum.public_user_profiles WHERE user_id = v_banned) THEN
        RAISE EXCEPTION 'fail: anon sees a banned user''s profile';
    END IF;
    BEGIN
        PERFORM ban_reason FROM forum.forum_user_profiles LIMIT 1;
        RAISE EXCEPTION 'fail: anon can read ban_reason';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;
    EXECUTE 'RESET ROLE';
END;
$$;

DO $$
BEGIN
    IF (SELECT relrowsecurity FROM pg_class WHERE oid = 'forum.forum_user_profiles'::regclass) IS NOT TRUE THEN
        RAISE EXCEPTION 'fail: forum_user_profiles lost RLS';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_class
         WHERE oid = 'forum.thread_tags_resolved'::regclass
           AND reloptions @> ARRAY['security_invoker=true']
    ) THEN
        RAISE EXCEPTION 'fail: thread_tags_resolved still runs as its owner';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_draft TEXT := (SELECT ref FROM public.__forum_views_fixture WHERE role = 'thread_draft');
    v_n INT;
BEGIN
    EXECUTE 'SET LOCAL ROLE anon';
    SELECT count(*) INTO v_n FROM forum.thread_tags_resolved WHERE thread_id = v_draft;
    EXECUTE 'RESET ROLE';
    IF v_n <> 1 THEN
        RAISE EXCEPTION 'fail: down did not restore the owner-rights view (% rows)', v_n;
    END IF;
END;
$$;
