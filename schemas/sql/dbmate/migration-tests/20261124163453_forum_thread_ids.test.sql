-- Companion test fixtures for 20261124163453_forum_thread_ids.
-- Run via: ./test-migration.sh 20261124163453_forum_thread_ids
--
-- After up: a thread takes the id it is given, or makes one as before; an
-- article's thread is published once, and a removed, buried or closed one is
-- reported and left alone. After down: the old function works and every thread
-- is still there.

-- SEED
DROP TABLE IF EXISTS public.__thread_ids_fixture;
CREATE TABLE public.__thread_ids_fixture (role TEXT PRIMARY KEY, ref TEXT);
INSERT INTO public.__thread_ids_fixture VALUES ('author', gen_random_uuid()::text), ('other', gen_random_uuid()::text);
INSERT INTO auth.users (id) SELECT ref::uuid FROM public.__thread_ids_fixture;
INSERT INTO profile.username (user_id, username)
SELECT ref::uuid, role || '_' || left(replace(ref, '-', ''), 10) FROM public.__thread_ids_fixture;
INSERT INTO staff.members (user_id, permissions) SELECT ref::uuid, x'40000000'::int FROM public.__thread_ids_fixture WHERE role = 'author';
INSERT INTO forum.spaces (slug, name)
SELECT 'test-ids-' || n || '-' || left(ref, 8), n FROM public.__thread_ids_fixture, unnest(ARRAY['home', 'also', 'shut']) n WHERE role = 'author';
INSERT INTO public.__thread_ids_fixture
SELECT s.name, s.id::text FROM forum.spaces s JOIN public.__thread_ids_fixture f ON f.role = 'author' AND s.slug = 'test-ids-' || s.name || '-' || left(f.ref, 8);

-- ASSERT_AFTER_UP
DO $$
DECLARE
    v_author UUID := (SELECT ref::uuid FROM public.__thread_ids_fixture WHERE role = 'author');
    v_other  UUID := (SELECT ref::uuid FROM public.__thread_ids_fixture WHERE role = 'other');
    v_home   UUID := (SELECT ref::uuid FROM public.__thread_ids_fixture WHERE role = 'home');
    v_also   UUID := (SELECT ref::uuid FROM public.__thread_ids_fixture WHERE role = 'also');
    v_shut   UUID := (SELECT ref::uuid FROM public.__thread_ids_fixture WHERE role = 'shut');
    v_id TEXT; v_made TEXT; v_got TEXT; v_bad TEXT; v_status forum.thread_status; v_space forum.space_status;
    v_tag INT; v_n INT; v_count INT; v_posts INT;
BEGIN
    IF (SELECT count(*) FROM pg_proc WHERE proname = 'service_create_thread' AND pronamespace = 'forum'::regnamespace) <> 1 THEN
        RAISE EXCEPTION 'fail: there is not exactly one service_create_thread';
    END IF;
    FOREACH v_bad IN ARRAY ARRAY['service_create_thread', 'service_publish_thread'] LOOP
        SELECT count(*) INTO v_n FROM pg_proc p WHERE p.proname = v_bad AND p.pronamespace = 'forum'::regnamespace
           AND NOT has_function_privilege('anon', p.oid, 'EXECUTE') AND NOT has_function_privilege('authenticated', p.oid, 'EXECUTE')
           AND has_function_privilege('service_role', p.oid, 'EXECUTE');
        IF v_n <> 1 THEN RAISE EXCEPTION 'fail: % can be called by the wrong roles', v_bad; END IF;
    END LOOP;

    -- No id: made as before.
    v_made := forum.service_create_thread(v_author, v_home, 'No id given', 'body', 'discussion', '{}', NULL);
    IF v_made !~ '^[0-9a-f]{32}$' THEN RAISE EXCEPTION 'fail: a made id is %', v_made; END IF;

    -- Given: kept exactly, and never twice.
    v_id := public.gen_ulid();
    v_got := forum.service_create_thread(v_author, v_home, 'Given an id', 'body', 'discussion', '{}', NULL, p_id => v_id);
    IF v_got <> v_id OR NOT EXISTS (SELECT 1 FROM forum.threads WHERE id = v_id) THEN RAISE EXCEPTION 'fail: the id was not kept'; END IF;
    SELECT thread_count INTO v_count FROM forum.spaces WHERE id = v_home;
    BEGIN
        PERFORM forum.service_create_thread(v_author, v_also, 'Same id again', 'body', 'discussion', '{}', NULL, p_id => v_id);
        RAISE EXCEPTION 'fail: one id made two threads';
    EXCEPTION WHEN unique_violation THEN NULL;
    END;
    IF (SELECT thread_count FROM forum.spaces WHERE id = v_home) <> v_count OR (SELECT title FROM forum.threads WHERE id = v_id) <> 'Given an id' THEN
        RAISE EXCEPTION 'fail: a refused create changed something';
    END IF;

    FOREACH v_bad IN ARRAY ARRAY[upper(public.gen_ulid()) || '', left(v_id, 31), v_id || 'a', '01HZX3K9Q4V7M2N8P5R6T1W0YB', '', v_id || E'\n', gen_random_uuid()::text] LOOP
        IF v_bad ~ '^[0-9a-f]{32}$' THEN CONTINUE; END IF;
        BEGIN
            PERFORM forum.service_create_thread(v_author, v_home, 'Bad id', 'body', 'discussion', '{}', NULL, p_id => v_bad);
            RAISE EXCEPTION 'fail: took the id %', v_bad;
        EXCEPTION WHEN raise_exception THEN
            IF SQLERRM <> 'invalid thread id' THEN RAISE; END IF;
        END;
    END LOOP;

    -- Published once, with its tags and listing.
    v_id := public.gen_ulid();
    INSERT INTO forum.tags (slug, name, created_by) VALUES ('ids-' || left(v_id, 14), 'ids', v_author) RETURNING id INTO v_tag;
    SELECT post_count INTO v_posts FROM forum.forum_user_profiles WHERE user_id = v_author;
    EXECUTE 'SET LOCAL ROLE service_role';
    v_got := forum.service_publish_thread(v_id, v_author, v_home, '  An article  ', 'body', ARRAY[v_tag], ARRAY[v_also]);
    v_made := forum.service_publish_thread(v_id, v_author, v_home, 'Renamed since', 'new body', ARRAY[v_tag], ARRAY[v_also]);
    EXECUTE 'RESET ROLE';
    IF v_got <> 'posted' OR v_made <> 'there' THEN RAISE EXCEPTION 'fail: published % then %', v_got, v_made; END IF;
    IF (SELECT title FROM forum.threads WHERE id = v_id) <> 'An article'
       OR (SELECT count(*) FROM forum.thread_tags WHERE thread_id = v_id) <> 1
       OR (SELECT count(*) FROM forum.thread_listings WHERE thread_id = v_id AND space_id = v_also) <> 1
       OR (SELECT post_count FROM forum.forum_user_profiles WHERE user_id = v_author) <> v_posts + 1 THEN
        RAISE EXCEPTION 'fail: the published thread is not as asked, or was made twice';
    END IF;
    BEGIN
        PERFORM forum.service_publish_thread(v_id, v_other, v_home, 'Taken', 'body');
        RAISE EXCEPTION 'fail: another author was told it is theirs';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%not this author%' THEN RAISE; END IF;
    END;
    BEGIN
        PERFORM forum.service_publish_thread(v_id, NULL, v_home, 'Nobody', 'body');
        RAISE EXCEPTION 'fail: nobody was told it is theirs';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%not this author%' THEN RAISE; END IF;
    END;
    BEGIN
        PERFORM forum.service_publish_thread(NULL, v_author, v_home, 'No id', 'body');
        RAISE EXCEPTION 'fail: published without an id';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%needs an id%' THEN RAISE; END IF;
    END;

    -- Every status a thread and a space can have.
    FOREACH v_status IN ARRAY enum_range(NULL::forum.thread_status) LOOP
        UPDATE forum.threads SET status = v_status WHERE id = v_id;
        v_got := forum.service_publish_thread(v_id, v_author, v_home, 'x', 'body');
        IF v_got <> (CASE WHEN v_status IN ('active', 'locked', 'archived', 'sold', 'expired') THEN 'there' ELSE 'hidden' END)
           OR (SELECT status FROM forum.threads WHERE id = v_id) <> v_status THEN
            RAISE EXCEPTION 'fail: a % thread answers %, or was changed', v_status, v_got;
        END IF;
    END LOOP;
    UPDATE forum.threads SET status = 'active' WHERE id = v_id;
    FOREACH v_space IN ARRAY enum_range(NULL::forum.space_status) LOOP
        UPDATE forum.spaces SET status = v_space WHERE id = v_home;
        v_got := forum.service_publish_thread(v_id, v_author, v_home, 'x', 'body');
        IF v_got <> (CASE WHEN v_space = 'active' THEN 'there' ELSE 'hidden' END) THEN RAISE EXCEPTION 'fail: in a % space it answers %', v_space, v_got; END IF;
    END LOOP;
    UPDATE forum.spaces SET status = 'active' WHERE id = v_home;

    -- Deleted on its own, and with its space.
    DELETE FROM forum.threads WHERE id = v_id;
    IF forum.service_publish_thread(v_id, v_author, v_home, 'x', 'body') <> 'hidden' OR forum.service_publish_thread(v_id, v_author, v_also, 'x', 'body') <> 'hidden' THEN
        RAISE EXCEPTION 'fail: a deleted thread was made again';
    END IF;
    PERFORM forum.service_restore_thread(v_id);
    DELETE FROM forum.spaces WHERE id = v_home;
    IF forum.service_publish_thread(v_id, v_author, v_also, 'x', 'body') <> 'hidden' THEN RAISE EXCEPTION 'fail: a buried space''s thread was made again'; END IF;

    -- A refused publish leaves nothing.
    v_made := public.gen_ulid();
    BEGIN
        PERFORM forum.service_publish_thread(v_made, v_author, v_home, 'Into a buried space', 'body');
        RAISE EXCEPTION 'fail: published into a buried space';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%not found or inactive%' THEN RAISE; END IF;
    END;
    UPDATE forum.spaces SET status = 'archived' WHERE id = v_shut;
    SELECT thread_count INTO v_count FROM forum.spaces WHERE id = v_also;
    BEGIN
        PERFORM forum.service_publish_thread(v_made, v_author, v_also, 'Listed in a closed space', 'body', NULL, ARRAY[v_shut]);
        RAISE EXCEPTION 'fail: listed in a closed space';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM LIKE 'fail:%' THEN RAISE; END IF;
    END;
    IF EXISTS (SELECT 1 FROM forum.threads WHERE id = v_made) OR (SELECT thread_count FROM forum.spaces WHERE id = v_also) <> v_count THEN
        RAISE EXCEPTION 'fail: a refused publish left something behind';
    END IF;
    PERFORM forum.service_restore_space(v_home);
    INSERT INTO public.__thread_ids_fixture VALUES ('kept', v_id);
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    v_author UUID := (SELECT ref::uuid FROM public.__thread_ids_fixture WHERE role = 'author');
    v_home   UUID := (SELECT ref::uuid FROM public.__thread_ids_fixture WHERE role = 'home');
BEGIN
    IF to_regproc('forum.service_publish_thread') IS NOT NULL THEN RAISE EXCEPTION 'fail: publish is still there'; END IF;
    IF (SELECT pronargs FROM pg_proc WHERE oid = 'forum.service_create_thread'::regproc) <> 12 THEN RAISE EXCEPTION 'fail: the old function is not back'; END IF;
    IF NOT has_function_privilege('service_role', 'forum.service_create_thread'::regproc::oid, 'EXECUTE')
       OR has_function_privilege('anon', 'forum.service_create_thread'::regproc::oid, 'EXECUTE') THEN RAISE EXCEPTION 'fail: grants after down'; END IF;
    PERFORM forum.service_create_thread(v_author, v_home, 'After down', 'body', 'discussion', '{}', NULL);
    IF NOT EXISTS (SELECT 1 FROM forum.threads WHERE id = (SELECT ref FROM public.__thread_ids_fixture WHERE role = 'kept')) THEN
        RAISE EXCEPTION 'fail: down lost a thread';
    END IF;
END;
$$;
