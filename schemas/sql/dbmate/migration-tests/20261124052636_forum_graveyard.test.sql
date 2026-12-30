-- Companion test fixtures for 20261124052636_forum_graveyard.
-- Run via: ./test-migration.sh 20261124052636_forum_graveyard
--
-- After up: deleting a space keeps the space, threads and comments, hides them
-- from everyone, a moderator cannot show or move a buried thread, and
-- restoring puts each back as it was. After down: the protection still holds.

-- SEED
DROP TABLE IF EXISTS public.__graveyard_fixture;
CREATE TABLE public.__graveyard_fixture (role TEXT PRIMARY KEY, ref TEXT);
INSERT INTO public.__graveyard_fixture VALUES ('author', gen_random_uuid()::text);
INSERT INTO auth.users (id) SELECT ref::uuid FROM public.__graveyard_fixture;
INSERT INTO profile.username (user_id, username)
SELECT ref::uuid, 'grave_' || left(replace(ref, '-', ''), 10) FROM public.__graveyard_fixture;

INSERT INTO staff.members (user_id, permissions) SELECT ref::uuid, x'40000000'::int FROM public.__graveyard_fixture WHERE role = 'author';

-- A wallet keeps its account from being deleted, so the leaver has none.
INSERT INTO public.__graveyard_fixture VALUES ('leaver', gen_random_uuid()::text);
ALTER TABLE auth.users DISABLE TRIGGER wallet_on_auth_user_created;
INSERT INTO auth.users (id) SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'leaver';
ALTER TABLE auth.users ENABLE TRIGGER wallet_on_auth_user_created;
INSERT INTO profile.username (user_id, username)
SELECT ref::uuid, 'leave_' || left(replace(ref, '-', ''), 10) FROM public.__graveyard_fixture WHERE role = 'leaver';

DO $$
DECLARE
    v_author UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'author');
    v_parent UUID; v_space UUID; v_other UUID; v_id TEXT;
BEGIN
    INSERT INTO forum.spaces (slug, name) VALUES ('test-grave-parent-' || left(v_author::text, 8), 'P') RETURNING id INTO v_parent;
    INSERT INTO forum.spaces (slug, name, parent_space_id) VALUES ('test-grave-' || left(v_author::text, 8), 'S', v_parent) RETURNING id INTO v_space;
    INSERT INTO forum.spaces (slug, name) VALUES ('test-grave-other-' || left(v_author::text, 8), 'O') RETURNING id INTO v_other;
    INSERT INTO public.__graveyard_fixture VALUES ('parent', v_parent), ('space', v_space), ('other', v_other);

    v_id := forum.service_create_thread(v_author, v_space, 'Live thread', 'body', 'discussion', '{}', NULL, p_also_space_ids => ARRAY[v_other]);
    INSERT INTO public.__graveyard_fixture VALUES ('live', v_id);
    INSERT INTO public.__graveyard_fixture VALUES ('comment', forum.service_create_comment(v_author, v_id, 'a comment'));
    INSERT INTO public.__graveyard_fixture VALUES ('second', forum.service_create_thread(v_author, v_space, 'Second thread', 'body', 'discussion', '{}', NULL));
    v_id := forum.service_create_thread(v_author, v_space, 'Locked thread', 'body', 'discussion', '{}', NULL);
    UPDATE forum.threads SET status = 'locked' WHERE id = v_id;
    INSERT INTO public.__graveyard_fixture VALUES ('locked', v_id);
    v_id := forum.service_create_thread(v_author, v_space, 'Removed thread', 'body', 'discussion', '{}', NULL);
    UPDATE forum.threads SET status = 'removed' WHERE id = v_id;
    INSERT INTO public.__graveyard_fixture VALUES ('removed', v_id);
    v_id := forum.service_create_thread(v_author, v_other, 'Elsewhere', 'body', 'discussion', '{}', NULL);
    INSERT INTO public.__graveyard_fixture VALUES ('elsewhere', v_id);
END;
$$;

-- ASSERT_AFTER_UP
DO $$
DECLARE
    v_author UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'author');
    v_space  UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'space');
    v_other  UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'other');
    v_parent UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'parent');
    v_live   TEXT := (SELECT ref FROM public.__graveyard_fixture WHERE role = 'live');
    v_locked TEXT := (SELECT ref FROM public.__graveyard_fixture WHERE role = 'locked');
    v_gone   TEXT := (SELECT ref FROM public.__graveyard_fixture WHERE role = 'removed');
    v_grave  UUID := (SELECT id FROM forum.spaces WHERE slug = 'graveyard');
    v_second TEXT := (SELECT ref FROM public.__graveyard_fixture WHERE role = 'second');
    v_kind forum.moderation_action_kind;
    v_n INT;
BEGIN
    IF v_grave IS NULL THEN RAISE EXCEPTION 'fail: no graveyard'; END IF;

    EXECUTE 'SET LOCAL ROLE service_role';
    DELETE FROM forum.spaces WHERE id = v_space;
    EXECUTE 'RESET ROLE';

    IF (SELECT (status, parent_space_id) FROM forum.spaces WHERE id = v_space) IS DISTINCT FROM ('suspended'::forum.space_status, v_grave) THEN
        RAISE EXCEPTION 'fail: the space is not in the graveyard';
    END IF;
    IF (SELECT count(*) FROM forum.threads WHERE space_id = v_space AND status = 'removed') <> 4 THEN
        RAISE EXCEPTION 'fail: a thread was lost or is still showing';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM forum.comments WHERE id = (SELECT ref FROM public.__graveyard_fixture WHERE role = 'comment')) THEN
        RAISE EXCEPTION 'fail: a comment was lost';
    END IF;
    IF (SELECT status FROM forum.threads WHERE id = (SELECT ref FROM public.__graveyard_fixture WHERE role = 'elsewhere')) <> 'active' THEN
        RAISE EXCEPTION 'fail: a thread in another space was touched';
    END IF;
    IF EXISTS (SELECT 1 FROM forum.service_fetch_feed(p_sort => 'new', p_limit => 100) f WHERE f.id IN (v_live, v_locked, v_gone))
       OR EXISTS (SELECT 1 FROM forum.service_fetch_feed(p_space_id => v_other, p_sort => 'new') f WHERE f.id = v_live) THEN
        RAISE EXCEPTION 'fail: a buried thread is in a feed';
    END IF;
    BEGIN
        PERFORM forum.service_create_comment(v_author, v_live, 'too late');
        RAISE EXCEPTION 'fail: a buried thread takes comments';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%not accepting comments%' THEN RAISE; END IF;
    END;

    -- A moderator acts on buried threads.
    FOREACH v_kind IN ARRAY ARRAY['thread_restore', 'thread_move']::forum.moderation_action_kind[] LOOP
        BEGIN
            PERFORM forum.service_record_moderation(p_moderator_id => v_author, p_kind => v_kind, p_target_kind => 'thread',
                p_target_id => v_live, p_reason => NULL, p_metadata_json => jsonb_build_object('space_id', v_other));
            RAISE EXCEPTION 'fail: % worked on a buried thread', v_kind;
        EXCEPTION WHEN raise_exception THEN
            IF SQLERRM NOT LIKE '%in the graveyard%' THEN RAISE; END IF;
        END;
    END LOOP;
    PERFORM forum.service_record_moderation(p_moderator_id => v_author, p_kind => 'thread_remove', p_target_kind => 'thread',
        p_target_id => v_second, p_reason => NULL);
    BEGIN
        UPDATE forum.threads SET space_id = v_space WHERE id = (SELECT ref FROM public.__graveyard_fixture WHERE role = 'elsewhere');
        RAISE EXCEPTION 'fail: a thread was moved into a buried space';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%in the graveyard%' THEN RAISE; END IF;
    END;
    BEGIN
        INSERT INTO forum.threads (title, body, author_id, space_id) VALUES ('late', 'body', v_author, v_space);
        RAISE EXCEPTION 'fail: a thread was posted in a buried space';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%in the graveyard%' THEN RAISE; END IF;
    END;

    EXECUTE 'SET LOCAL ROLE service_role';
    BEGIN
        DELETE FROM forum.graveyard_spaces WHERE space_id = v_space;
        RAISE EXCEPTION 'fail: service_role erased a burial record';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    EXECUTE 'RESET ROLE';

    EXECUTE 'SET LOCAL ROLE authenticated';
    SELECT count(*) INTO v_n FROM forum.comments WHERE thread_id = v_live;
    IF v_n <> 0 THEN RAISE EXCEPTION 'fail: a member reads a buried thread''s comments'; END IF;
    BEGIN
        PERFORM forum.service_restore_space(v_space);
        RAISE EXCEPTION 'fail: a member can restore';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    EXECUTE 'RESET ROLE';

    EXECUTE 'SET LOCAL ROLE anon';
    SELECT count(*) INTO v_n FROM forum.threads WHERE id IN (v_live, v_locked, v_gone);
    IF v_n <> 0 THEN RAISE EXCEPTION 'fail: anon reads a buried thread'; END IF;
    SELECT count(*) INTO v_n FROM forum.comments WHERE thread_id = v_live;
    IF v_n <> 0 THEN RAISE EXCEPTION 'fail: anon reads a buried thread''s comments'; END IF;
    SELECT count(*) INTO v_n FROM forum.spaces WHERE id IN (v_space, v_grave);
    IF v_n <> 0 THEN RAISE EXCEPTION 'fail: anon reads the graveyard'; END IF;
    BEGIN
        PERFORM 1 FROM forum.graveyard_threads LIMIT 1;
        RAISE EXCEPTION 'fail: anon reads the burial records';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM forum.service_restore_space(v_space);
        RAISE EXCEPTION 'fail: anon can restore';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    EXECUTE 'RESET ROLE';

    BEGIN
        DELETE FROM forum.spaces WHERE id = v_space;
        RAISE EXCEPTION 'fail: a buried space was deleted again';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%already in the graveyard%' THEN RAISE; END IF;
    END;
    BEGIN
        DELETE FROM forum.spaces WHERE id = v_grave;
        RAISE EXCEPTION 'fail: the graveyard was deleted';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%graveyard cannot be deleted%' THEN RAISE; END IF;
    END;
    BEGIN
        TRUNCATE forum.spaces CASCADE;
        RAISE EXCEPTION 'fail: spaces were truncated';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%cannot be truncated%' THEN RAISE; END IF;
    END;
    BEGIN
        UPDATE forum.spaces SET status = 'active' WHERE id = v_space;
        RAISE EXCEPTION 'fail: a buried space was opened by hand';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%restore it first%' THEN RAISE; END IF;
    END;
    BEGIN
        UPDATE forum.spaces SET parent_space_id = v_space WHERE id = v_other;
        RAISE EXCEPTION 'fail: a space was put under a buried one';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%is in the graveyard%' THEN RAISE; END IF;
    END;
    BEGIN
        UPDATE forum.spaces SET slug = 'not-the-graveyard' WHERE id = v_grave;
        RAISE EXCEPTION 'fail: the graveyard was renamed';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%graveyard cannot be changed%' THEN RAISE; END IF;
    END;

    EXECUTE 'SET LOCAL ROLE service_role';
    v_n := forum.service_restore_space(v_space);
    EXECUTE 'RESET ROLE';
    IF v_n <> 2 THEN RAISE EXCEPTION 'fail: % threads restored, not 2', v_n; END IF;
    IF (SELECT status FROM forum.threads WHERE id = v_second) <> 'removed' THEN
        RAISE EXCEPTION 'fail: restore undid a moderator''s removal';
    END IF;
    IF (SELECT thread_count FROM forum.spaces WHERE id = v_space) <> 2 THEN
        RAISE EXCEPTION 'fail: thread_count drifted';
    END IF;
    EXECUTE 'SET LOCAL ROLE anon';
    SELECT count(*) INTO v_n FROM forum.comments WHERE thread_id = v_live;
    EXECUTE 'RESET ROLE';
    IF v_n <> 1 THEN RAISE EXCEPTION 'fail: a restored thread''s comments do not show'; END IF;
    IF (SELECT (status, parent_space_id) FROM forum.spaces WHERE id = v_space) IS DISTINCT FROM ('active'::forum.space_status, v_parent) THEN
        RAISE EXCEPTION 'fail: the space did not come back as it was';
    END IF;
    IF (SELECT status FROM forum.threads WHERE id = v_live) <> 'active'
       OR (SELECT status FROM forum.threads WHERE id = v_locked) <> 'locked'
       OR (SELECT status FROM forum.threads WHERE id = v_gone) <> 'removed' THEN
        RAISE EXCEPTION 'fail: a thread did not come back as it was';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM forum.service_fetch_feed(p_space_id => v_other, p_sort => 'new') f WHERE f.id = v_live) THEN
        RAISE EXCEPTION 'fail: the listing did not come back';
    END IF;
    IF EXISTS (SELECT 1 FROM forum.graveyard_threads WHERE space_id = v_space) THEN
        RAISE EXCEPTION 'fail: a restored space left records behind';
    END IF;

    BEGIN
        DELETE FROM forum.spaces WHERE id = v_parent;
        RAISE EXCEPTION 'fail: a space was buried with spaces still under it';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%has spaces under it%' THEN RAISE; END IF;
    END;
    DELETE FROM forum.spaces WHERE id = v_space;
    IF (SELECT status FROM forum.spaces WHERE id = v_space) <> 'suspended' THEN
        RAISE EXCEPTION 'fail: a restored space cannot be buried again';
    END IF;
    DELETE FROM forum.spaces WHERE id = v_parent;
    BEGIN
        PERFORM forum.service_restore_space(v_space);
        RAISE EXCEPTION 'fail: a space was restored under a buried one';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%restore the space above%' THEN RAISE; END IF;
    END;
    PERFORM forum.service_restore_space(v_parent);
    PERFORM forum.service_restore_space(v_space);
    IF (SELECT parent_space_id FROM forum.spaces WHERE id = v_space) IS DISTINCT FROM v_parent THEN
        RAISE EXCEPTION 'fail: a restored space lost its parent';
    END IF;
    DELETE FROM forum.spaces WHERE id = v_space;
    IF (SELECT confdeltype FROM pg_constraint WHERE conname = 'threads_space_id_fkey' AND convalidated) <> 'r' THEN
        RAISE EXCEPTION 'fail: the RESTRICT is missing or not validated';
    END IF;
END;
$$;

-- Threads deleted on their own.
DO $$
DECLARE
    v_author UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'author');
    v_other  UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'other');
    v_leaver UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'leaver');
    v_id TEXT; v_gone TEXT; v_kept TEXT; v_comment TEXT; v_n INT; v_before INT;
BEGIN
    v_id := forum.service_create_thread(v_author, v_other, 'Deleted on its own', 'body', 'discussion', '{}', NULL);
    v_comment := forum.service_create_comment(v_author, v_id, 'kept too');
    SELECT thread_count INTO v_before FROM forum.spaces WHERE id = v_other;

    EXECUTE 'SET LOCAL ROLE service_role';
    DELETE FROM forum.threads WHERE id = v_id;
    EXECUTE 'RESET ROLE';
    IF (SELECT status FROM forum.threads WHERE id = v_id) IS DISTINCT FROM 'removed' OR NOT EXISTS (SELECT 1 FROM forum.comments WHERE id = v_comment) THEN
        RAISE EXCEPTION 'fail: a deleted thread or its comment is gone, or still showing';
    END IF;
    IF (SELECT thread_count FROM forum.spaces WHERE id = v_other) <> v_before - 1 THEN RAISE EXCEPTION 'fail: count after delete'; END IF;
    EXECUTE 'SET LOCAL ROLE anon';
    SELECT (SELECT count(*) FROM forum.threads WHERE id = v_id) + (SELECT count(*) FROM forum.comments WHERE thread_id = v_id) INTO v_n;
    EXECUTE 'RESET ROLE';
    IF v_n <> 0 THEN RAISE EXCEPTION 'fail: anon reads a deleted thread'; END IF;
    -- A delete of many, one already buried, buries the rest.
    v_kept := forum.service_create_thread(v_author, v_other, 'Deleted among others', 'body', 'discussion', '{}', NULL);
    DELETE FROM forum.threads WHERE id IN (v_id, v_kept);
    IF (SELECT count(*) FROM forum.graveyard_threads WHERE thread_id IN (v_id, v_kept) AND space_id IS NULL AND status = 'active') <> 2 THEN
        RAISE EXCEPTION 'fail: deleting many lost or skipped one';
    END IF;
    PERFORM forum.service_restore_thread(v_kept);
    v_before := v_before + 1;

    BEGIN
        TRUNCATE forum.threads CASCADE;
        RAISE EXCEPTION 'fail: threads were truncated';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%cannot be truncated%' THEN RAISE; END IF;
    END;

    -- Its space goes too, and comes back without it.
    DELETE FROM forum.spaces WHERE id = v_other;
    BEGIN
        PERFORM forum.service_restore_thread(v_id);
        RAISE EXCEPTION 'fail: a thread was restored into a buried space';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%restore the space of thread%' THEN RAISE; END IF;
    END;
    BEGIN
        PERFORM forum.service_restore_thread((SELECT ref FROM public.__graveyard_fixture WHERE role = 'elsewhere'));
        RAISE EXCEPTION 'fail: a thread was restored out of its buried space';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%buried with its space%' THEN RAISE; END IF;
    END;
    PERFORM forum.service_restore_space(v_other);
    IF (SELECT status FROM forum.threads WHERE id = v_id) <> 'removed' THEN RAISE EXCEPTION 'fail: the space brought back a deleted thread'; END IF;

    EXECUTE 'SET LOCAL ROLE service_role';
    IF NOT forum.service_restore_thread(v_id) THEN RAISE EXCEPTION 'fail: not restored'; END IF;
    EXECUTE 'RESET ROLE';
    IF (SELECT status FROM forum.threads WHERE id = v_id) <> 'active' OR (SELECT thread_count FROM forum.spaces WHERE id = v_other) <> v_before THEN
        RAISE EXCEPTION 'fail: a thread did not come back as it was';
    END IF;

    DELETE FROM forum.threads WHERE id = v_id;
    PERFORM forum.service_record_moderation(p_moderator_id => v_author, p_kind => 'thread_remove', p_target_kind => 'thread', p_target_id => v_id, p_reason => NULL);
    IF forum.service_restore_thread(v_id) OR (SELECT status FROM forum.threads WHERE id = v_id) <> 'removed' THEN
        RAISE EXCEPTION 'fail: restore undid a moderator''s removal of a thread';
    END IF;

    -- Closing an account still takes its threads, buried or not, and nobody else's.
    v_gone := forum.service_create_thread(v_leaver, v_other, 'Theirs', 'body', 'discussion', '{}', NULL);
    v_kept := forum.service_create_thread(v_leaver, v_other, 'Theirs, buried', 'body', 'discussion', '{}', NULL);
    DELETE FROM forum.threads WHERE id = v_kept;

    -- An owner that cannot read auth.users must not take that for a closed
    -- account. The role comes back with the block if any of this fails.
    ALTER FUNCTION forum.bury_thread() OWNER TO postgres;
    ALTER ROLE postgres NOSUPERUSER NOBYPASSRLS;
    BEGIN
        DELETE FROM auth.users WHERE id = v_leaver;
        RAISE EXCEPTION 'fail: an account was closed though auth.users could not be read';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%cannot be read%' THEN RAISE; END IF;
    END;
    BEGIN
        DELETE FROM forum.threads WHERE id = v_gone;
        RAISE EXCEPTION 'fail: a thread was recorded as buried but not hidden';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%could not be hidden%' THEN RAISE; END IF;
    END;
    ALTER ROLE postgres SUPERUSER BYPASSRLS;
    IF NOT EXISTS (SELECT 1 FROM forum.threads WHERE id = v_gone AND status = 'active')
       OR EXISTS (SELECT 1 FROM forum.graveyard_threads WHERE thread_id = v_gone) THEN
        RAISE EXCEPTION 'fail: a thread was lost or half buried';
    END IF;

    DELETE FROM auth.users WHERE id = v_leaver;
    IF EXISTS (SELECT 1 FROM forum.threads WHERE id IN (v_gone, v_kept)) OR EXISTS (SELECT 1 FROM forum.graveyard_threads WHERE thread_id = v_kept) THEN
        RAISE EXCEPTION 'fail: a closed account left threads behind';
    END IF;
    IF EXISTS (SELECT 1 FROM forum.threads t WHERE NOT EXISTS (SELECT 1 FROM auth.users u WHERE u.id = t.author_id)) THEN
        RAISE EXCEPTION 'fail: a thread points at nobody';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
DECLARE
    v_space UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'space');
    v_other UUID := (SELECT ref::uuid FROM public.__graveyard_fixture WHERE role = 'other');
BEGIN
    IF (SELECT count(*) FROM forum.threads WHERE space_id = v_space) <> 4 THEN
        RAISE EXCEPTION 'fail: down lost threads';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM forum.graveyard_spaces WHERE space_id = v_space) THEN
        RAISE EXCEPTION 'fail: down lost the burial records';
    END IF;
    DELETE FROM forum.spaces WHERE slug = 'gaming';
    IF NOT EXISTS (SELECT 1 FROM forum.spaces WHERE slug = 'gaming' AND status = 'suspended') THEN
        RAISE EXCEPTION 'fail: the gaming rollback deletes a space again';
    END IF;
    PERFORM forum.service_restore_space((SELECT id FROM forum.spaces WHERE slug = 'gaming'));
    BEGIN
        TRUNCATE forum.spaces CASCADE;
        RAISE EXCEPTION 'fail: spaces were truncated after down';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM NOT LIKE '%cannot be truncated%' THEN RAISE; END IF;
    END;
    ALTER TABLE forum.spaces DISABLE TRIGGER spaces_bury;
    BEGIN
        DELETE FROM forum.spaces WHERE id = v_other;
        RAISE EXCEPTION 'fail: with the trigger off, a space with threads was deleted';
    EXCEPTION WHEN foreign_key_violation THEN NULL;
    END;
    ALTER TABLE forum.spaces ENABLE TRIGGER spaces_bury;
END;
$$;
