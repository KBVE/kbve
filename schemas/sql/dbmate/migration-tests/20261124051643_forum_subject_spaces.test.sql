-- Companion test fixtures for 20261124051643_forum_subject_spaces.
-- Run via: ./test-migration.sh 20261124051643_forum_subject_spaces
--
-- The harness applies the target once before SEED and its down keeps the rows,
-- so SEED edits one of them to prove a second up leaves it alone.
-- After up: a member can post in all four spaces, list a Civics thread in Tech,
-- and not announce or sell there; every other space is unchanged.
-- After down: every space and thread is still there.

-- SEED
DROP TABLE IF EXISTS public.__forum_spaces_before;
CREATE TABLE public.__forum_spaces_before AS
SELECT slug, to_jsonb(s) AS row FROM forum.spaces s
 WHERE slug NOT IN ('civics', 'markets', 'tech', 'lounge');

UPDATE forum.spaces SET description = 'kept as edited' WHERE slug = 'lounge';

DROP TABLE IF EXISTS public.__forum_spaces_fixture;
CREATE TABLE public.__forum_spaces_fixture (role TEXT PRIMARY KEY, ref TEXT);
INSERT INTO public.__forum_spaces_fixture VALUES ('author', gen_random_uuid()::text);
INSERT INTO auth.users (id) SELECT ref::uuid FROM public.__forum_spaces_fixture;
INSERT INTO profile.username (user_id, username)
SELECT ref::uuid, 'spaces_' || left(replace(ref, '-', ''), 10) FROM public.__forum_spaces_fixture;

-- ASSERT_AFTER_UP
DO $$
BEGIN
    IF (SELECT count(*) FROM forum.spaces
         WHERE slug IN ('civics', 'markets', 'tech', 'lounge')
           AND status = 'active' AND post_policy = 'open' AND NOT nsfw) <> 4 THEN
        RAISE EXCEPTION 'fail: the four spaces are not all open';
    END IF;
    IF (SELECT string_agg(name || ':' || sort_order, ',' ORDER BY sort_order) FROM forum.spaces
         WHERE slug IN ('civics', 'markets', 'tech', 'lounge')) <> 'Civics:60,Markets:70,Tech:80,Lounge:90' THEN
        RAISE EXCEPTION 'fail: names or order are not as written';
    END IF;
    IF (SELECT description FROM forum.spaces WHERE slug = 'lounge') <> 'kept as edited' THEN
        RAISE EXCEPTION 'fail: up overwrote a space that was already there';
    END IF;
    IF EXISTS (SELECT 1 FROM public.__forum_spaces_before b
                LEFT JOIN forum.spaces s USING (slug)
                WHERE s.slug IS NULL OR to_jsonb(s) IS DISTINCT FROM b.row) THEN
        RAISE EXCEPTION 'fail: an existing space changed';
    END IF;
END;
$$;

DO $$
DECLARE
    v_author UUID := (SELECT ref::uuid FROM public.__forum_spaces_fixture WHERE role = 'author');
    v_space  RECORD;
    v_bad    forum.thread_type;
    v_id     TEXT;
BEGIN
    FOR v_space IN SELECT id, slug FROM forum.spaces WHERE slug IN ('civics', 'markets', 'tech', 'lounge') LOOP
        v_id := forum.service_create_thread(v_author, v_space.id, 'A thread in ' || v_space.slug, 'body', 'discussion', '{}', NULL);
        INSERT INTO public.__forum_spaces_fixture VALUES ('thread_' || v_space.slug, v_id);
        FOREACH v_bad IN ARRAY ARRAY['marketplace', 'auction', 'announcement']::forum.thread_type[] LOOP
            BEGIN
                PERFORM forum.service_create_thread(v_author, v_space.id, 'Not allowed here', 'body', v_bad, '{}', NULL);
                RAISE EXCEPTION 'fail: % accepted in %', v_bad, v_space.slug;
            EXCEPTION WHEN raise_exception THEN
                IF SQLERRM NOT LIKE '%not permitted in space%' THEN RAISE; END IF;
            END;
        END LOOP;
    END LOOP;

    v_id := forum.service_create_thread(
        v_author, (SELECT id FROM forum.spaces WHERE slug = 'civics'), 'Listed in two spaces', 'body', 'discussion', '{}', NULL,
        p_also_space_ids => ARRAY[(SELECT id FROM forum.spaces WHERE slug = 'tech')]);
    INSERT INTO public.__forum_spaces_fixture VALUES ('thread_listed', v_id);
    IF NOT EXISTS (SELECT 1 FROM forum.service_fetch_feed(p_space_id => (SELECT id FROM forum.spaces WHERE slug = 'tech'), p_sort => 'new') f WHERE f.id = v_id) THEN
        RAISE EXCEPTION 'fail: a Civics thread listed in Tech is missing from its feed';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN
DO $$
BEGIN
    IF (SELECT count(*) FROM forum.spaces WHERE slug IN ('civics', 'markets', 'tech', 'lounge')) <> 4 THEN
        RAISE EXCEPTION 'fail: down removed a space';
    END IF;
    IF EXISTS (SELECT 1 FROM public.__forum_spaces_before b
                LEFT JOIN forum.spaces s USING (slug) WHERE s.slug IS NULL) THEN
        RAISE EXCEPTION 'fail: down removed an existing space';
    END IF;
    IF (SELECT count(*) FROM forum.threads t JOIN public.__forum_spaces_fixture f ON f.ref = t.id) <> 5 THEN
        RAISE EXCEPTION 'fail: down removed a thread';
    END IF;
END;
$$;
