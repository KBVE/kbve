-- Companion test fixtures for 20261119180000_meme_client_writes_held_to_review.
-- Run via: ./test-migration.sh 20261119180000_meme_client_writes_held_to_review
--
-- Writes are made as a signed-in client (role authenticated, a JWT sub) the
-- way PostgREST makes them. After up: an edit sends a published meme back to
-- review, client inserts cannot seed counters or moderation fields, a
-- reaction cannot be moved to another meme, and a save cannot go into
-- someone else's collection. After down: the edit and the save go through.

-- SEED

DROP TABLE IF EXISTS public.__meme_fixture;
CREATE TABLE public.__meme_fixture (k TEXT PRIMARY KEY, v TEXT NOT NULL);
INSERT INTO public.__meme_fixture (k, v) VALUES
    ('u1', gen_random_uuid()::text),
    ('u2', gen_random_uuid()::text);
INSERT INTO auth.users (id) SELECT v::uuid FROM public.__meme_fixture;

-- ASSERT_AFTER_UP

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__meme_fixture WHERE k = p_k $$;
CREATE OR REPLACE FUNCTION pg_temp.act_as(p_role TEXT, p_k TEXT) RETURNS VOID
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM set_config('request.jwt.claims',
        CASE WHEN p_k IS NULL THEN '' ELSE json_build_object('sub', pg_temp.fx(p_k), 'role', p_role)::text END, true);
    PERFORM set_config('role', p_role, true);
END $$;

DO $$
DECLARE
    v_pub    TEXT;
    v_other  TEXT;
    v_mine   TEXT;
    v_coll1  TEXT;
    v_coll2  TEXT;
    v_report TEXT;
    v_comm   TEXT;
    r        RECORD;
BEGIN
    PERFORM pg_temp.act_as('service_role', NULL);
    INSERT INTO meme.memes (author_id, asset_url, title, status, published_at)
    VALUES (pg_temp.fx('u1')::uuid, 'https://example.com/a.png', 'published', 3, now())
    RETURNING id INTO v_pub;
    INSERT INTO meme.memes (author_id, asset_url, title, status, published_at)
    VALUES (pg_temp.fx('u1')::uuid, 'https://example.com/b.png', 'other', 3, now())
    RETURNING id INTO v_other;
    INSERT INTO public.__meme_fixture VALUES ('pub', v_pub), ('other', v_other);

    UPDATE meme.memes SET title = 'service edit' WHERE id = v_pub;
    IF (SELECT status FROM meme.memes WHERE id = v_pub) <> 3 THEN
        RAISE EXCEPTION 'fail: a service edit unpublished the meme';
    END IF;

    PERFORM pg_temp.act_as('authenticated', 'u1');
    INSERT INTO meme.memes (author_id, asset_url, status, reaction_count, view_count,
                            save_count, published_at, content_hash)
    VALUES (pg_temp.fx('u1')::uuid, 'https://example.com/c.png', 1, 999, 999, 999, now(), 'abc')
    RETURNING id INTO v_mine;
    UPDATE meme.memes SET title = 'swapped' WHERE id = v_pub;
    INSERT INTO meme.meme_collections (owner_id, name) VALUES (pg_temp.fx('u1')::uuid, 'u1 coll')
    RETURNING id INTO v_coll1;

    PERFORM pg_temp.act_as('authenticated', 'u2');
    INSERT INTO meme.meme_reactions (meme_id, user_id, reaction) VALUES (v_pub, pg_temp.fx('u2')::uuid, 1);
    UPDATE meme.meme_reactions SET meme_id = v_other WHERE user_id = pg_temp.fx('u2')::uuid;
    INSERT INTO meme.meme_comments (meme_id, author_id, body, reply_count, reaction_count)
    VALUES (v_other, pg_temp.fx('u2')::uuid, 'hi', 50, 50) RETURNING id INTO v_comm;
    INSERT INTO meme.meme_collections (owner_id, name, meme_count) VALUES (pg_temp.fx('u2')::uuid, 'u2 coll', 50)
    RETURNING id INTO v_coll2;
    INSERT INTO meme.meme_reports (meme_id, reporter_id, reason, resolved, resolved_by, resolution_note, resolved_at)
    VALUES (v_other, pg_temp.fx('u2')::uuid, 1, true, pg_temp.fx('u2')::uuid, 'self-closed', now())
    RETURNING id INTO v_report;
    INSERT INTO meme.meme_saves (meme_id, user_id, collection_id) VALUES (v_other, pg_temp.fx('u2')::uuid, v_coll2);
    BEGIN
        INSERT INTO meme.meme_saves (meme_id, user_id, collection_id) VALUES (v_other, pg_temp.fx('u2')::uuid, v_coll1);
        RAISE EXCEPTION 'fail: a save went into another user''s collection';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;
    INSERT INTO public.__meme_fixture VALUES ('coll1', v_coll1);

    PERFORM pg_temp.act_as('none', NULL);

    SELECT * INTO r FROM meme.memes WHERE id = v_mine;
    IF r.reaction_count <> 0 OR r.view_count <> 0 OR r.save_count <> 0
       OR r.published_at IS NOT NULL OR r.content_hash IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a client insert seeded counters or audit fields: %', r;
    END IF;
    IF (SELECT status FROM meme.memes WHERE id = v_pub) <> 2 THEN
        RAISE EXCEPTION 'fail: an author edit left the meme published';
    END IF;
    IF (SELECT meme_id FROM meme.meme_reactions WHERE user_id = pg_temp.fx('u2')::uuid) <> v_pub THEN
        RAISE EXCEPTION 'fail: a reaction moved to another meme';
    END IF;
    IF (SELECT reply_count + reaction_count FROM meme.meme_comments WHERE id = v_comm) <> 0 THEN
        RAISE EXCEPTION 'fail: a client comment seeded its counters';
    END IF;
    IF (SELECT meme_count FROM meme.meme_collections WHERE id = v_coll2) > 1 THEN
        RAISE EXCEPTION 'fail: a client collection seeded its meme_count';
    END IF;
    SELECT * INTO r FROM meme.meme_reports WHERE id = v_report;
    IF r.resolved OR r.resolved_by IS NOT NULL OR r.resolution_note IS NOT NULL OR r.resolved_at IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a client report arrived resolved: %', r;
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

CREATE OR REPLACE FUNCTION pg_temp.fx(p_k TEXT) RETURNS TEXT
LANGUAGE sql AS $$ SELECT v FROM public.__meme_fixture WHERE k = p_k $$;
CREATE OR REPLACE FUNCTION pg_temp.act_as(p_role TEXT, p_k TEXT) RETURNS VOID
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM set_config('request.jwt.claims',
        CASE WHEN p_k IS NULL THEN '' ELSE json_build_object('sub', pg_temp.fx(p_k), 'role', p_role)::text END, true);
    PERFORM set_config('role', p_role, true);
END $$;

DO $$
DECLARE
    v_other TEXT := pg_temp.fx('other');
BEGIN
    PERFORM pg_temp.act_as('authenticated', 'u1');
    UPDATE meme.memes SET title = 'swapped after down' WHERE id = v_other;

    PERFORM pg_temp.act_as('authenticated', 'u2');
    INSERT INTO meme.meme_saves (meme_id, user_id, collection_id)
    VALUES (v_other, pg_temp.fx('u2')::uuid, pg_temp.fx('coll1'));

    PERFORM pg_temp.act_as('none', NULL);
    IF (SELECT status FROM meme.memes WHERE id = v_other) <> 3 THEN
        RAISE EXCEPTION 'fail: down still sends an edited meme back to review';
    END IF;
    IF to_regprocedure('meme.protect_client_insert()') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: down left meme.protect_client_insert';
    END IF;
END;
$$;

DROP TABLE IF EXISTS public.__meme_fixture;
