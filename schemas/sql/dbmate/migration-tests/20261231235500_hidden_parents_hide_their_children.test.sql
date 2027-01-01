-- Companion test for 20261231235500_hidden_parents_hide_their_children.
-- Run via: ./test-migration.sh 20261231235500_hidden_parents_hide_their_children
--
-- A visible, a hidden and a scheduled thread, and a visible and a hidden meme,
-- each with the same children. A signed-out reader and a stranger see only the
-- visible parents'. The author also sees their scheduled thread's and their hidden
-- meme's. The stranger commented on and reacted to the hidden meme, still sees
-- only their own, and can take both back.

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
    v_other_user UUID := (SELECT v::uuid FROM public.__hidden_fixture WHERE k = 'stranger');
    v_space  UUID;
    v_other  UUID;
    v_tag    INTEGER;
    v_thread TEXT;
    v_comm   TEXT;
    v_meme   TEXT;
    v_k      TEXT;
BEGIN
    PERFORM set_config('role', 'service_role', true);
    INSERT INTO forum.spaces (slug, name)
    VALUES ('test-hidden-' || left(v_author::text, 8), 'H') RETURNING id INTO v_space;
    INSERT INTO forum.spaces (slug, name)
    VALUES ('test-hidden-o-' || left(v_author::text, 8), 'O') RETURNING id INTO v_other;
    FOREACH v_k IN ARRAY ARRAY['open', 'hidden', 'scheduled'] LOOP
        v_thread := forum.service_create_thread(v_author, v_space, v_k || ' thread', 'body', 'discussion', '{}', NULL);
        v_comm := forum.service_create_comment(v_author, v_thread, 'a comment');
        INSERT INTO meme.memes (author_id, asset_url, title, status, published_at)
        VALUES (v_author, 'https://example.com/' || v_k || '.png', v_k, 3, now()) RETURNING id INTO v_meme;
        INSERT INTO meme.meme_comments (meme_id, author_id, body) VALUES
            (v_meme, v_author, 'a comment'), (v_meme, v_other_user, 'a stranger''s comment');
        INSERT INTO meme.meme_reactions (meme_id, user_id, reaction) VALUES (v_meme, v_author, 1), (v_meme, v_other_user, 2);
        INSERT INTO meme.meme_card_stats (meme_id, flavor_text) VALUES (v_meme, 'a card');
        INSERT INTO public.__hidden_fixture VALUES
            (v_k || '_thread', v_thread), (v_k || '_comment', v_comm), (v_k || '_meme', v_meme);
    END LOOP;
    PERFORM set_config('role', 'postgres', true);

    SELECT id INTO v_tag FROM forum.tags LIMIT 1;
    IF v_tag IS NULL THEN
        INSERT INTO forum.tags (slug, name, created_by, canonical_id) VALUES ('test-hidden', 'test-hidden', v_author, 0) RETURNING id INTO v_tag;
    END IF;
    FOREACH v_k IN ARRAY ARRAY['open', 'hidden', 'scheduled'] LOOP
        v_thread := (SELECT v FROM public.__hidden_fixture f WHERE f.k = v_k || '_thread');
        v_comm := (SELECT v FROM public.__hidden_fixture f WHERE f.k = v_k || '_comment');
        INSERT INTO forum.thread_tags (thread_id, tag_id) VALUES (v_thread, v_tag);
        INSERT INTO forum.thread_listings (thread_id, space_id, added_by) VALUES (v_thread, v_other, v_author);
        -- Only an auction takes bids; here it matters who reads one, not who places it.
        PERFORM set_config('session_replication_role', 'replica', true);
        INSERT INTO forum.auction_bids (thread_id, bidder_id, amount, currency) VALUES (v_thread, v_author, 5, 'usd');
        PERFORM set_config('session_replication_role', 'origin', true);
        INSERT INTO forum.reactions (parent_kind, parent_id, user_id, kind)
        SELECT p.kind::forum.attachment_parent_kind, p.id, v_author, (enum_range(NULL::forum.reaction_kind))[1]
          FROM (VALUES ('thread', v_thread), ('comment', v_comm)) AS p(kind, id);
        INSERT INTO forum.attachments (parent_kind, parent_id, kind, url, uploader_id)
        SELECT p.kind::forum.attachment_parent_kind, p.id, 'image', 'https://example.com/x.png', v_author
          FROM (VALUES ('thread', v_thread), ('comment', v_comm)) AS p(kind, id);
    END LOOP;
    UPDATE forum.threads SET status = 'removed'
     WHERE id = (SELECT v FROM public.__hidden_fixture f WHERE f.k = 'hidden_thread');
    UPDATE forum.threads SET status = 'scheduled', scheduled_at = now() + interval '1 day'
     WHERE id = (SELECT v FROM public.__hidden_fixture f WHERE f.k = 'scheduled_thread');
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
    v_rows INTEGER;
BEGIN
    FOREACH v_who IN ARRAY ARRAY['anon', 'author', 'stranger'] LOOP
        PERFORM set_config('request.jwt.claims', CASE WHEN v_who = 'anon' THEN '' ELSE json_build_object(
            'sub', (SELECT v FROM public.__hidden_fixture WHERE k = v_who), 'role', 'authenticated')::text END, true);
        PERFORM set_config('role', CASE WHEN v_who = 'anon' THEN 'anon' ELSE 'authenticated' END, true);

        FOREACH v_kind IN ARRAY ARRAY['open', 'hidden', 'scheduled'] LOOP
            SELECT ARRAY[
                (SELECT count(*) FROM forum.thread_tags WHERE thread_id = t.v),
                (SELECT count(*) FROM forum.thread_listings WHERE thread_id = t.v),
                (SELECT count(*) FROM forum.auction_bids WHERE thread_id = t.v),
                (SELECT count(*) FROM forum.reactions WHERE parent_id = t.v),
                (SELECT count(*) FROM forum.attachments WHERE parent_id = t.v)
            ] INTO v_got FROM public.__hidden_fixture t WHERE t.k = v_kind || '_thread';
            v_want := CASE WHEN v_kind = 'open' OR (v_kind = 'scheduled' AND v_who = 'author') THEN 1 ELSE 0 END;
            IF v_got <> array_fill(v_want, ARRAY[5]) THEN
                RAISE EXCEPTION 'fail: % reads % of the % thread''s tags, listings, bids, reactions, attachments',
                    v_who, v_got, v_kind;
            END IF;
        END LOOP;

        FOREACH v_kind IN ARRAY ARRAY['open', 'hidden'] LOOP
            SELECT ARRAY[
                (SELECT count(*) FROM forum.reactions WHERE parent_id = c.v),
                (SELECT count(*) FROM forum.attachments WHERE parent_id = c.v)
            ] INTO v_got FROM public.__hidden_fixture c WHERE c.k = v_kind || '_comment';
            v_want := CASE WHEN v_kind = 'open' THEN 1 ELSE 0 END;
            IF v_got <> array_fill(v_want, ARRAY[2]) THEN
                RAISE EXCEPTION 'fail: % reads % of the % reply''s reactions, attachments', v_who, v_got, v_kind;
            END IF;

            SELECT ARRAY[
                (SELECT count(*) FROM meme.meme_card_stats WHERE meme_id = m.v),
                (SELECT count(*) FROM meme.meme_comments WHERE meme_id = m.v),
                (SELECT count(*) FROM meme.meme_reactions WHERE meme_id = m.v)
            ] INTO v_got FROM public.__hidden_fixture m WHERE m.k = v_kind || '_meme';
            IF v_got <> (CASE WHEN v_kind = 'open' OR v_who = 'author' THEN ARRAY[1, 2, 2]
                             WHEN v_who = 'stranger' THEN ARRAY[0, 1, 1]
                             ELSE ARRAY[0, 0, 0] END) THEN
                RAISE EXCEPTION 'fail: % reads % of the % meme''s card, comments, reactions', v_who, v_got, v_kind;
            END IF;
        END LOOP;

        IF v_who = 'stranger' THEN
            DELETE FROM meme.meme_reactions
             WHERE meme_id = (SELECT v FROM public.__hidden_fixture WHERE k = 'hidden_meme');
            GET DIAGNOSTICS v_rows = ROW_COUNT;
            IF v_rows <> 1 THEN
                RAISE EXCEPTION 'fail: a reaction on a hidden meme cannot be taken back';
            END IF;
            DELETE FROM meme.meme_comments
             WHERE meme_id = (SELECT v FROM public.__hidden_fixture WHERE k = 'hidden_meme');
            GET DIAGNOSTICS v_rows = ROW_COUNT;
            IF v_rows <> 1 THEN
                RAISE EXCEPTION 'fail: a comment on a hidden meme cannot be taken back';
            END IF;
        END IF;
        PERFORM set_config('role', 'postgres', true);
    END LOOP;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_policies WHERE schemaname IN ('forum', 'meme')
                AND policyname <> 'service_role_full_access'
                AND tablename IN ('thread_tags', 'thread_listings', 'reactions', 'attachments', 'auction_bids',
                                  'meme_comments', 'meme_reactions', 'meme_card_stats')
                AND cmd = 'SELECT' AND (qual = 'true' OR qual NOT LIKE '%EXISTS%')) THEN
        RAISE EXCEPTION 'fail: a rollback reopened the children of hidden parents';
    END IF;
END $$;
