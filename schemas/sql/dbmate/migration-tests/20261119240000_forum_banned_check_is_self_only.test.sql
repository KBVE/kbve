-- Companion test fixtures for 20261119240000_forum_banned_check_is_self_only.
-- Run via: ./test-migration.sh 20261119240000_forum_banned_check_is_self_only
--
-- After up: authenticated cannot call is_user_banned(uuid) about anyone, can
-- call is_caller_banned() about itself, which reports a ban correctly, and
-- the insert policies use it. After down: authenticated has is_user_banned.

-- SEED
DROP TABLE IF EXISTS public.__forum_ban_fixture;
CREATE TABLE public.__forum_ban_fixture (role TEXT PRIMARY KEY, id UUID);
INSERT INTO public.__forum_ban_fixture VALUES ('banned', gen_random_uuid()), ('fine', gen_random_uuid());
INSERT INTO auth.users (id) SELECT id FROM public.__forum_ban_fixture;
INSERT INTO forum.forum_user_profiles (user_id, is_banned)
SELECT id, role = 'banned' FROM public.__forum_ban_fixture
ON CONFLICT (user_id) DO UPDATE SET is_banned = EXCLUDED.is_banned;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_banned UUID := (SELECT id FROM public.__forum_ban_fixture WHERE role = 'banned');
    v_fine   UUID := (SELECT id FROM public.__forum_ban_fixture WHERE role = 'fine');
BEGIN
    IF has_function_privilege('authenticated', 'forum.is_user_banned(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated can still ask about any user';
    END IF;

    PERFORM set_config('request.jwt.claims', json_build_object('sub', v_banned, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    IF NOT forum.is_caller_banned() THEN
        RAISE EXCEPTION 'fail: a banned caller is not reported banned';
    END IF;
    EXECUTE 'RESET ROLE';

    PERFORM set_config('request.jwt.claims', json_build_object('sub', v_fine, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    IF forum.is_caller_banned() THEN
        RAISE EXCEPTION 'fail: a caller in good standing is reported banned';
    END IF;
    EXECUTE 'RESET ROLE';

    IF NOT EXISTS (SELECT 1 FROM pg_policy WHERE polname = 'threads_author_insert'
                    AND pg_get_expr(polwithcheck, polrelid) LIKE '%is_caller_banned()%') THEN
        RAISE EXCEPTION 'fail: threads_author_insert does not use is_caller_banned';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF NOT has_function_privilege('authenticated', 'forum.is_user_banned(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore authenticated EXECUTE';
    END IF;
    IF to_regprocedure('forum.is_caller_banned()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: down left is_caller_banned';
    END IF;
END
$$;
