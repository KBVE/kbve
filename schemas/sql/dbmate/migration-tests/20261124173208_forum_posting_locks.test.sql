-- Companion test fixtures for 20261124173208_forum_posting_locks.
-- Run via: ./test-migration.sh 20261124173208_forum_posting_locks
--
-- One session cannot deadlock with itself, so this holds the locks to what a
-- second one would need: posting must not take a lock that another post's
-- count update waits for, and replying must take the one its own update needs.
-- After down: the shared locks are back.

-- SEED
SELECT 1;

-- ASSERT_AFTER_UP
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_proc WHERE pronamespace = 'forum'::regnamespace AND prosrc ~ 'FOR SHARE') THEN
        RAISE EXCEPTION 'fail: a forum function takes a shared row lock';
    END IF;
    IF (SELECT prosrc FROM pg_proc WHERE oid = 'forum.assert_can_post_in'::regproc) !~ 'FOR KEY SHARE'
       OR (SELECT prosrc FROM pg_proc WHERE oid = 'forum.service_create_comment'::regproc) !~ 'FOR NO KEY UPDATE' THEN
        RAISE EXCEPTION 'fail: the posting locks are not the ones written';
    END IF;
    IF (SELECT count(*) FROM pg_proc
         WHERE oid IN ('forum.assert_can_post_in'::regproc, 'forum.service_create_comment'::regproc)
           AND prosecdef AND provolatile = 'v' AND proconfig = ARRAY['search_path=""']) <> 2 THEN
        RAISE EXCEPTION 'fail: a function lost its definer rights, its search_path, or is not volatile';
    END IF;
    IF (SELECT position('FOR NO KEY UPDATE' IN prosrc) > position('not accepting comments' IN prosrc) OR prosrc !~ 'not accepting comments'
          FROM pg_proc WHERE oid = 'forum.service_create_comment'::regproc) THEN
        RAISE EXCEPTION 'fail: a reply does not look again after its lock';
    END IF;
    IF has_function_privilege('anon', 'forum.service_create_comment'::regproc::oid, 'EXECUTE')
       OR has_function_privilege('authenticated', 'forum.assert_can_post_in'::regproc::oid, 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'forum.service_create_comment'::regproc::oid, 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: the grants changed';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    IF (SELECT count(*) FROM pg_proc WHERE pronamespace = 'forum'::regnamespace AND prosrc ~ 'FOR SHARE') <> 2 THEN
        RAISE EXCEPTION 'fail: down did not put the locks back';
    END IF;
END;
$$;
