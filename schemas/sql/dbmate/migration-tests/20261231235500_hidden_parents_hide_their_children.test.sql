-- Companion test for 20261231235500_hidden_parents_hide_their_children.
-- Run via: ./test-migration.sh 20261231235500_hidden_parents_hide_their_children
--
-- One visible and one hidden parent of each kind, with the same children. A
-- signed-out reader and a stranger must see only the visible parent's.

-- SEED

DROP TABLE IF EXISTS public.__hidden_fixture;
CREATE TABLE public.__hidden_fixture (k TEXT PRIMARY KEY, v TEXT NOT NULL);
GRANT ALL ON public.__hidden_fixture TO anon, authenticated, service_role;
INSERT INTO public.__hidden_fixture (k, v) VALUES
    ('author', gen_random_uuid()::text),
    ('stranger', gen_random_uuid()::text);
INSERT INTO auth.users (id) SELECT v::uuid FROM public.__hidden_fixture;
INSERT INTO profile.username (user_id, username)
SELECT v::uuid, 'hide_' || left(replace(v, '-', ''), 10) FROM public.__hidden_fixture;

DO $$
DECLARE
    v_author UUID := (SELECT v::uuid FROM public.__hidden_fixture WHERE k = 'author');
    v_space  UUID;
    v_tag    INTEGER;
    v_thread TEXT;
    v_comm   TEXT;
    v_meme   TEXT;
    v_k      TEXT;
BEGIN
    PERFORM set_config('role', 'service_role', true);
    INSERT INTO forum.spaces (slug, name)
    VALUES ('test-hidden-' || left(v_author::text, 8), 'H') RETURNING id INTO v_space;
    FOREACH v_k IN ARRAY ARRAY['open', 'hidden'] LOOP
        v_thread := forum.service_create_thread(v_author, v_space, v_k || ' thread', 'body', 'discussion', '{}', NULL);
        v_comm := forum.service_create_comment(v_author, v_thread, 'a comment');
        INSERT INTO meme.memes (author_id, asset_url, title, status, published_at)
        VALUES (v_author, 'https://example.com/' || v_k || '.png', v_k, 3, now()) RETURNING id INTO v_meme;
        INSERT INTO meme.meme_comments (meme_id, author_id, body) VALUES (v_meme, v_author, 'a comment');
        INSERT INTO public.__hidden_fixture VALUES
            (v_k || '_thread', v_thread), (v_k || '_comment', v_comm), (v_k || '_meme', v_meme);
    END LOOP;
    PERFORM set_config('role', 'postgres', true);

    SELECT id INTO v_tag FROM forum.tags LIMIT 1;
    IF v_tag IS NULL THEN
        INSERT INTO forum.tags (slug, name, created_by, canonical_id) VALUES ('test-hidden', 'test-hidden', v_author, 0) RETURNING id INTO v_tag;
    END IF;
    FOREACH v_k IN ARRAY ARRAY['open', 'hidden'] LOOP
        v_thread := (SELECT v FROM public.__hidden_fixture f WHERE f.k = v_k || '_thread');
        v_comm := (SELECT v FROM public.__hidden_fixture f WHERE f.k = v_k || '_comment');
        INSERT INTO forum.thread_tags (thread_id, tag_id) VALUES (v_thread, v_tag);
        INSERT INTO forum.reactions (parent_kind, parent_id, user_id, kind)
        SELECT p.kind::forum.attachment_parent_kind, p.id, v_author, (enum_range(NULL::forum.reaction_kind))[1]
          FROM (VALUES ('thread', v_thread), ('comment', v_comm)) AS p(kind, id);
        INSERT INTO forum.attachments (parent_kind, parent_id, kind, url, uploader_id)
        SELECT p.kind::forum.attachment_parent_kind, p.id, 'image', 'https://example.com/x.png', v_author
          FROM (VALUES ('thread', v_thread), ('comment', v_comm)) AS p(kind, id);
    END LOOP;
    UPDATE forum.threads SET status = 'removed'
     WHERE id = (SELECT v FROM public.__hidden_fixture f WHERE f.k = 'hidden_thread');
    UPDATE meme.memes SET status = 5
     WHERE id = (SELECT v FROM public.__hidden_fixture f WHERE f.k = 'hidden_meme');
END $$;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_who  TEXT;
    v_kind TEXT;
    v_want INTEGER;
    v_got  INTEGER[];
BEGIN
    FOREACH v_who IN ARRAY ARRAY['anon', 'stranger', 'author'] LOOP
        PERFORM set_config('request.jwt.claims', CASE WHEN v_who = 'anon' THEN '' ELSE json_build_object(
            'sub', (SELECT v FROM public.__hidden_fixture WHERE k = v_who), 'role', 'authenticated')::text END, true);
        PERFORM set_config('role', CASE WHEN v_who = 'anon' THEN 'anon' ELSE 'authenticated' END, true);
        FOREACH v_kind IN ARRAY ARRAY['open', 'hidden'] LOOP
            SELECT ARRAY[
                (SELECT count(*) FROM forum.thread_tags WHERE thread_id = t.v),
                (SELECT count(*) FROM forum.reactions WHERE parent_id IN (t.v, c.v)),
                (SELECT count(*) FROM forum.attachments WHERE parent_id IN (t.v, c.v)),
                (SELECT count(*) FROM meme.meme_comments WHERE meme_id = m.v)
            ] INTO v_got
              FROM public.__hidden_fixture t, public.__hidden_fixture c, public.__hidden_fixture m
             WHERE t.k = v_kind || '_thread' AND c.k = v_kind || '_comment' AND m.k = v_kind || '_meme';
            v_want := CASE WHEN v_kind = 'open' THEN 1 ELSE 0 END;
            IF v_got[1:3] <> ARRAY[v_want, 2 * v_want, 2 * v_want] THEN
                RAISE EXCEPTION 'fail: % reads % of the % thread''s tags, reactions, attachments', v_who, v_got[1:3], v_kind;
            END IF;
            IF v_who = 'author' THEN v_want := 1; END IF;
            IF v_got[4] <> v_want THEN
                RAISE EXCEPTION 'fail: % reads % comments of the % meme', v_who, v_got[4], v_kind;
            END IF;
        END LOOP;
        PERFORM set_config('role', 'postgres', true);
    END LOOP;
    IF (SELECT qual FROM pg_policies WHERE schemaname = 'forum' AND policyname = 'auction_bids_public_read') = 'true' THEN
        RAISE EXCEPTION 'fail: bids are readable whatever their thread';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_policies WHERE schemaname IN ('forum', 'meme')
                AND tablename IN ('thread_tags', 'reactions', 'attachments', 'auction_bids', 'meme_comments')
                AND cmd = 'SELECT' AND qual = 'true') THEN
        RAISE EXCEPTION 'fail: a rollback reopened the children of hidden parents';
    END IF;
END $$;
