-- migrate:up

-- ============================================================
-- FORUM — a thread can be given its id, and an article's thread is
-- published once.
--
-- CityVote makes the id with gen_ulid()'s recipe when a story is
-- started, so the story links to its thread before it exists. The
-- primary key then allows one thread per id in any space, buried
-- or removed ones included. Callers that give no id are unchanged.
--
-- Source of truth: schemas/sql/schema/forum/forum_rpcs.sql
-- Depends on: 20261124052636_forum_graveyard
-- ============================================================

DROP FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ, UUID[]);

CREATE FUNCTION forum.service_create_thread(
    p_author_id     UUID,
    p_space_id      UUID,
    p_title         TEXT,
    p_body          TEXT,
    p_thread_type   forum.thread_type,
    p_type_data     JSONB,
    p_tag_ids       INTEGER[],
    p_slug          TEXT DEFAULT NULL,
    p_nsfw          BOOLEAN DEFAULT FALSE,
    p_locale        TEXT DEFAULT NULL,
    p_scheduled_at  TIMESTAMPTZ DEFAULT NULL,
    p_also_space_ids UUID[]     DEFAULT NULL,
    p_id            TEXT        DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_thread_id     TEXT;
    v_resolved_tags INTEGER[];
    v_status        forum.thread_status;
BEGIN
    IF forum.is_user_banned(p_author_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    PERFORM forum.assert_user_has_username(p_author_id);

    IF p_title IS NULL OR length(trim(p_title)) < 3 OR length(p_title) > 180 THEN
        RAISE EXCEPTION 'invalid thread title length';
    END IF;
    IF p_body IS NULL OR length(p_body) < 1 OR length(p_body) > 50000 THEN
        RAISE EXCEPTION 'invalid thread body length';
    END IF;
    IF p_slug IS NOT NULL AND length(p_slug) > 160 THEN
        RAISE EXCEPTION 'slug too long';
    END IF;
    IF p_tag_ids IS NOT NULL AND array_length(p_tag_ids, 1) > 20 THEN
        RAISE EXCEPTION 'too many tags (max 20, got %)', array_length(p_tag_ids, 1);
    END IF;

    IF p_id IS NOT NULL AND p_id !~ '^[0-9a-f]{32}$' THEN
        RAISE EXCEPTION 'invalid thread id';
    END IF;

    PERFORM forum.assert_can_post_in(p_author_id, p_space_id, p_thread_type);

    PERFORM forum.service_ensure_user_profile(p_author_id);

    v_status := CASE
        WHEN p_scheduled_at IS NOT NULL AND p_scheduled_at > NOW() THEN 'scheduled'::forum.thread_status
        ELSE 'active'::forum.thread_status
    END;

    INSERT INTO forum.threads (
        id, title, body, author_id, space_id, thread_type, type_data,
        slug, nsfw, locale, scheduled_at, status, last_activity_at
    )
    VALUES (
        COALESCE(p_id, public.gen_ulid()), p_title, p_body, p_author_id, p_space_id, p_thread_type, COALESCE(p_type_data, '{}'::JSONB),
        p_slug, p_nsfw, p_locale, p_scheduled_at, v_status, NOW()
    )
    RETURNING id INTO v_thread_id;

    v_resolved_tags := forum.service_resolve_tag_ids(p_tag_ids);
    IF array_length(v_resolved_tags, 1) IS NOT NULL THEN
        INSERT INTO forum.thread_tags (thread_id, tag_id)
        SELECT v_thread_id, t
          FROM unnest(v_resolved_tags) AS t
        ON CONFLICT (thread_id, tag_id) DO NOTHING;
        UPDATE forum.tags
           SET usage_count = usage_count + 1
         WHERE id = ANY(v_resolved_tags);
    END IF;

    UPDATE forum.spaces
       SET thread_count = thread_count + 1,
           updated_at = NOW()
     WHERE id = p_space_id;

    UPDATE forum.forum_user_profiles
       SET post_count = post_count + 1,
           last_active_at = NOW()
     WHERE user_id = p_author_id;

    IF array_length(p_also_space_ids, 1) IS NOT NULL THEN
        PERFORM forum.apply_thread_listings(p_author_id, v_thread_id, p_also_space_ids);
    END IF;

    RETURN v_thread_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ, UUID[], TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ, UUID[], TEXT)
    TO service_role;

-- ===========================================
-- service_publish_thread — make the thread an article carries the id of,
-- once. 'posted' when it made it, 'there' when it is readable already, and
-- 'hidden' when it exists and is not, which is left so. Raises as
-- service_create_thread does, and for an id that is someone else's thread.
-- ===========================================
CREATE FUNCTION forum.service_publish_thread(
    p_id             TEXT,
    p_author_id      UUID,
    p_space_id       UUID,
    p_title          TEXT,
    p_body           TEXT,
    p_tag_ids        INTEGER[] DEFAULT NULL,
    p_also_space_ids UUID[]    DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '3s'
AS $$
DECLARE
    v_open   BOOLEAN;
    v_author UUID;
BEGIN
    IF p_id IS NULL THEN
        RAISE EXCEPTION 'a published thread needs an id';
    END IF;

    -- Two runs at once: the second waits, then finds the first one's thread.
    PERFORM pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('forum.publish:' || p_id, 0));

    SELECT t.status IN ('active', 'locked', 'archived', 'sold', 'expired') AND s.status = 'active', t.author_id
      INTO v_open, v_author
      FROM forum.threads t
      JOIN forum.spaces s ON s.id = t.space_id
     WHERE t.id = p_id;
    IF FOUND THEN
        IF v_author IS DISTINCT FROM p_author_id THEN
            RAISE EXCEPTION 'thread % is not this author''s', p_id;
        END IF;
        RETURN CASE WHEN v_open THEN 'there' ELSE 'hidden' END;
    END IF;

    PERFORM forum.service_create_thread(
        p_author_id, p_space_id, trim(p_title), p_body, 'discussion', '{}'::JSONB, p_tag_ids,
        p_locale => 'en', p_also_space_ids => p_also_space_ids, p_id => p_id);
    RETURN 'posted';
END;
$$;

REVOKE ALL ON FUNCTION forum.service_publish_thread(TEXT, UUID, UUID, TEXT, TEXT, INTEGER[], UUID[])
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_publish_thread(TEXT, UUID, UUID, TEXT, TEXT, INTEGER[], UUID[])
    TO service_role;

-- migrate:down

-- Functions only; threads keep the ids they have.
DROP FUNCTION forum.service_publish_thread(TEXT, UUID, UUID, TEXT, TEXT, INTEGER[], UUID[]);
DROP FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ, UUID[], TEXT);

CREATE OR REPLACE FUNCTION forum.service_create_thread(
    p_author_id     UUID,
    p_space_id      UUID,
    p_title         TEXT,
    p_body          TEXT,
    p_thread_type   forum.thread_type,
    p_type_data     JSONB,
    p_tag_ids       INTEGER[],
    p_slug          TEXT DEFAULT NULL,
    p_nsfw          BOOLEAN DEFAULT FALSE,
    p_locale        TEXT DEFAULT NULL,
    p_scheduled_at  TIMESTAMPTZ DEFAULT NULL,
    p_also_space_ids UUID[]     DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_thread_id     TEXT;
    v_resolved_tags INTEGER[];
    v_status        forum.thread_status;
BEGIN
    IF forum.is_user_banned(p_author_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    PERFORM forum.assert_user_has_username(p_author_id);

    IF p_title IS NULL OR length(trim(p_title)) < 3 OR length(p_title) > 180 THEN
        RAISE EXCEPTION 'invalid thread title length';
    END IF;
    IF p_body IS NULL OR length(p_body) < 1 OR length(p_body) > 50000 THEN
        RAISE EXCEPTION 'invalid thread body length';
    END IF;
    IF p_slug IS NOT NULL AND length(p_slug) > 160 THEN
        RAISE EXCEPTION 'slug too long';
    END IF;
    IF p_tag_ids IS NOT NULL AND array_length(p_tag_ids, 1) > 20 THEN
        RAISE EXCEPTION 'too many tags (max 20, got %)', array_length(p_tag_ids, 1);
    END IF;

    PERFORM forum.assert_can_post_in(p_author_id, p_space_id, p_thread_type);

    PERFORM forum.service_ensure_user_profile(p_author_id);

    v_status := CASE
        WHEN p_scheduled_at IS NOT NULL AND p_scheduled_at > NOW() THEN 'scheduled'::forum.thread_status
        ELSE 'active'::forum.thread_status
    END;

    INSERT INTO forum.threads (
        title, body, author_id, space_id, thread_type, type_data,
        slug, nsfw, locale, scheduled_at, status, last_activity_at
    )
    VALUES (
        p_title, p_body, p_author_id, p_space_id, p_thread_type, COALESCE(p_type_data, '{}'::JSONB),
        p_slug, p_nsfw, p_locale, p_scheduled_at, v_status, NOW()
    )
    RETURNING id INTO v_thread_id;

    v_resolved_tags := forum.service_resolve_tag_ids(p_tag_ids);
    IF array_length(v_resolved_tags, 1) IS NOT NULL THEN
        INSERT INTO forum.thread_tags (thread_id, tag_id)
        SELECT v_thread_id, t
          FROM unnest(v_resolved_tags) AS t
        ON CONFLICT (thread_id, tag_id) DO NOTHING;
        UPDATE forum.tags
           SET usage_count = usage_count + 1
         WHERE id = ANY(v_resolved_tags);
    END IF;

    UPDATE forum.spaces
       SET thread_count = thread_count + 1,
           updated_at = NOW()
     WHERE id = p_space_id;

    UPDATE forum.forum_user_profiles
       SET post_count = post_count + 1,
           last_active_at = NOW()
     WHERE user_id = p_author_id;

    IF array_length(p_also_space_ids, 1) IS NOT NULL THEN
        PERFORM forum.apply_thread_listings(p_author_id, v_thread_id, p_also_space_ids);
    END IF;

    RETURN v_thread_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ, UUID[])
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ, UUID[])
    TO service_role;
