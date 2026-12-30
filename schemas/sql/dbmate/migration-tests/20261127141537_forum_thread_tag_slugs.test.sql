-- Companion test fixtures for 20261127141537_forum_thread_tag_slugs.
-- Run via: ./test-migration.sh 20261127141537_forum_thread_tag_slugs
--
-- After up: a thread's slugs become its tags, and a thread refused for its
-- author, its space or a listing makes none. After down: the old function is back.

-- SEED
DROP TABLE IF EXISTS public.__tag_slugs_fixture;
CREATE TABLE public.__tag_slugs_fixture (role TEXT PRIMARY KEY, ref TEXT);
INSERT INTO public.__tag_slugs_fixture VALUES
    ('author', gen_random_uuid()::text), ('banned', gen_random_uuid()::text), ('nameless', gen_random_uuid()::text);
INSERT INTO auth.users (id) SELECT ref::uuid FROM public.__tag_slugs_fixture;
INSERT INTO profile.username (user_id, username)
SELECT ref::uuid, role || '_' || left(replace(ref, '-', ''), 10) FROM public.__tag_slugs_fixture WHERE role <> 'nameless';
INSERT INTO forum.spaces (slug, name, post_policy, status)
SELECT 'test-tagslugs-' || n || '-' || left(ref, 8), n, CASE WHEN n = 'staff' THEN 'staff' ELSE 'open' END,
       CASE WHEN n = 'shut' THEN 'archived' ELSE 'active' END::forum.space_status
  FROM public.__tag_slugs_fixture, unnest(ARRAY['home', 'staff', 'shut']) n WHERE role = 'author';
INSERT INTO public.__tag_slugs_fixture
SELECT s.name, s.id::text FROM forum.spaces s JOIN public.__tag_slugs_fixture f ON f.role = 'author' AND s.slug = 'test-tagslugs-' || s.name || '-' || left(f.ref, 8);
SELECT forum.service_ensure_user_profile(ref::uuid) FROM public.__tag_slugs_fixture WHERE role = 'banned';
UPDATE forum.forum_user_profiles SET is_banned = TRUE
 WHERE user_id = (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'banned');

-- ASSERT_AFTER_UP
DO $$
DECLARE
    v_author   UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'author');
    v_banned   UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'banned');
    v_nameless UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'nameless');
    v_home     UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'home');
    v_staff    UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'staff');
    v_shut     UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'shut');
    v_tag      TEXT := 'tagslugs-' || left(replace(v_author::text, '-', ''), 12);
    v_id       TEXT;
    v_case     RECORD;
BEGIN
    IF (SELECT count(*) FROM pg_proc WHERE proname = 'service_create_thread' AND pronamespace = 'forum'::regnamespace) <> 1 THEN
        RAISE EXCEPTION 'fail: there is not exactly one service_create_thread';
    END IF;
    IF has_function_privilege('anon', 'forum.service_create_thread'::regproc::oid, 'EXECUTE')
       OR has_function_privilege('authenticated', 'forum.service_create_thread'::regproc::oid, 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'forum.service_create_thread'::regproc::oid, 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: grants after up';
    END IF;

    FOR v_case IN
        SELECT * FROM (VALUES
            (v_banned, v_home, NULL::UUID[], 'banned'),
            (v_nameless, v_home, NULL::UUID[], 'nameless'),
            (v_author, v_staff, NULL::UUID[], 'staff'),
            (v_author, v_home, ARRAY[v_shut], 'listed')
        ) AS c(author, space, also, what)
    LOOP
        BEGIN
            PERFORM forum.service_create_thread(v_case.author, v_case.space, 'Refused', 'body', 'discussion', '{}', '{}',
                p_also_space_ids => v_case.also, p_tag_slugs => ARRAY[v_tag || '-' || v_case.what]);
            RAISE EXCEPTION 'fail: the % thread was made', v_case.what;
        EXCEPTION WHEN raise_exception THEN
            IF SQLERRM LIKE 'fail:%' THEN RAISE; END IF;
        END;
        IF EXISTS (SELECT 1 FROM forum.tags WHERE slug = v_tag || '-' || v_case.what) THEN
            RAISE EXCEPTION 'fail: the refused % thread left its tag', v_case.what;
        END IF;
    END LOOP;

    v_id := forum.service_create_thread(v_author, v_home, 'Tagged', 'body', 'discussion', '{}', '{}',
        p_tag_slugs => ARRAY[v_tag, upper(v_tag)]);
    IF (SELECT array_agg(t.slug) FROM forum.thread_tags tt JOIN forum.tags t ON t.id = tt.tag_id WHERE tt.thread_id = v_id) <> ARRAY[v_tag] THEN
        RAISE EXCEPTION 'fail: the thread is not tagged with its slug';
    END IF;

    v_id := forum.service_create_thread(v_author, v_home, 'Untagged', 'body', 'discussion', '{}', NULL);
    IF EXISTS (SELECT 1 FROM forum.thread_tags WHERE thread_id = v_id) THEN
        RAISE EXCEPTION 'fail: a thread without slugs was tagged';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    v_author UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'author');
    v_home   UUID := (SELECT ref::uuid FROM public.__tag_slugs_fixture WHERE role = 'home');
BEGIN
    IF (SELECT pronargs FROM pg_proc WHERE oid = 'forum.service_create_thread'::regproc) <> 13 THEN
        RAISE EXCEPTION 'fail: the old function is not back';
    END IF;
    IF NOT has_function_privilege('service_role', 'forum.service_create_thread'::regproc::oid, 'EXECUTE')
       OR has_function_privilege('anon', 'forum.service_create_thread'::regproc::oid, 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: grants after down';
    END IF;
    PERFORM forum.service_create_thread(v_author, v_home, 'After down', 'body', 'discussion', '{}', NULL);
END;
$$;
