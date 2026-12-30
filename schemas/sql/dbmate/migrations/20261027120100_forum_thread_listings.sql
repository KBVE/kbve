-- migrate:up

-- ============================================================
-- FORUM — a thread is listed in spaces beyond its home, and a space
-- can be staff-only.
--
-- threads.space_id stays the one home. forum.thread_listings adds a
-- thread to other spaces' feeds, capped by forum.settings, which an
-- UPDATE raises or lowers without a migration. spaces.post_policy
-- makes Announcements staff-only, for new threads and listings alike.
--
-- service_create_thread takes the listings in the same transaction as
-- the thread; its new parameter defaults, so a caller that does not
-- send it is unchanged. service_fetch_feed returns two more columns,
-- hot_rank (so a hot feed can page) and listed, which changes its row
-- type and so needs a DROP; readers ignore columns they do not know.
--
-- Source of truth: schemas/sql/schema/forum/forum_core.sql, forum_rpcs.sql
-- Depends on: 20261027120000, 20261027120050
-- ============================================================

-- ===========================================
-- SETTINGS — forum-wide knobs, one row. A typed column per knob, so a
-- typo cannot exist and each value carries its own bounds.
-- ===========================================

CREATE TABLE forum.settings (
    id                   BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    -- Extra spaces a thread may be listed in beyond its home. 0 turns
    -- listing off. The ceiling bounds the listed half of a space feed,
    -- which is sorted per page rather than read from an index.
    max_thread_listings  SMALLINT NOT NULL DEFAULT 2
        CHECK (max_thread_listings BETWEEN 0 AND 10),
    updated_at           TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

INSERT INTO forum.settings DEFAULT VALUES;

CREATE TRIGGER settings_updated_at
    BEFORE UPDATE ON forum.settings
    FOR EACH ROW EXECUTE FUNCTION forum.update_updated_at();

-- ===========================================
-- SPACES — who may start or list a thread in a space. Text with a
-- CHECK rather than an enum, so a new policy is a constraint swap
-- instead of an ALTER TYPE that cannot run beside its first use.
-- ===========================================

ALTER TABLE forum.spaces
    ADD COLUMN post_policy TEXT NOT NULL DEFAULT 'open'
        CONSTRAINT spaces_post_policy_valid CHECK (post_policy IN ('open', 'staff'));

UPDATE forum.spaces SET post_policy = 'staff' WHERE slug = 'announcements';

-- ===========================================
-- THREAD LISTINGS — a thread shown in spaces beyond its home. The home
-- stays threads.space_id: the URL, the breadcrumb, the space's
-- thread_count and moves all go by it. A listing only adds the thread to
-- another space's feed; comments, votes and status stay the thread's.
-- ===========================================

CREATE TABLE forum.thread_listings (
    thread_id   TEXT NOT NULL REFERENCES forum.threads(id) ON DELETE CASCADE,
    space_id    UUID NOT NULL REFERENCES forum.spaces(id) ON DELETE CASCADE,
    added_by    UUID REFERENCES auth.users(id) ON DELETE SET NULL,
    added_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    -- 'removed' is a moderator's call and outlives the author's edits;
    -- an author taking a listing back deletes the row instead.
    status      TEXT NOT NULL DEFAULT 'active'
        CONSTRAINT thread_listings_status_valid CHECK (status IN ('active', 'removed')),
    removed_by  UUID REFERENCES auth.users(id) ON DELETE SET NULL,
    removed_at  TIMESTAMPTZ,
    pinned      BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (thread_id, space_id),
    CONSTRAINT thread_listings_removed_stamped
        CHECK ((status = 'removed') = (removed_at IS NOT NULL))
);

CREATE INDEX idx_thread_listings_space_active
    ON forum.thread_listings (space_id, thread_id)
    WHERE status = 'active';

CREATE OR REPLACE FUNCTION forum.thread_listing_not_home()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM forum.threads
         WHERE id = NEW.thread_id AND space_id = NEW.space_id
    ) THEN
        RAISE EXCEPTION 'a thread is not listed in its own space';
    END IF;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION forum.thread_listing_not_home() FROM PUBLIC;

CREATE TRIGGER thread_listings_not_home
    BEFORE INSERT OR UPDATE OF thread_id, space_id ON forum.thread_listings
    FOR EACH ROW EXECUTE FUNCTION forum.thread_listing_not_home();

-- A thread moved into a space it was listed in is home there now, so
-- the listing would show it twice.
CREATE OR REPLACE FUNCTION forum.thread_moved_drop_listing()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    DELETE FROM forum.thread_listings
     WHERE thread_id = NEW.id AND space_id = NEW.space_id;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION forum.thread_moved_drop_listing() FROM PUBLIC;

CREATE TRIGGER threads_moved_drop_listing
    AFTER UPDATE OF space_id ON forum.threads
    FOR EACH ROW
    WHEN (OLD.space_id IS DISTINCT FROM NEW.space_id)
    EXECUTE FUNCTION forum.thread_moved_drop_listing();

ALTER TABLE forum.settings        ENABLE ROW LEVEL SECURITY;
ALTER TABLE forum.thread_listings ENABLE ROW LEVEL SECURITY;
ALTER TABLE forum.settings        FORCE ROW LEVEL SECURITY;
ALTER TABLE forum.thread_listings FORCE ROW LEVEL SECURITY;

CREATE POLICY settings_public_read ON forum.settings
    FOR SELECT TO anon, authenticated
    USING (TRUE);

CREATE POLICY thread_listings_public_read ON forum.thread_listings
    FOR SELECT TO anon, authenticated
    USING (status = 'active');

GRANT SELECT ON forum.settings        TO anon, authenticated;
GRANT SELECT ON forum.thread_listings TO anon, authenticated;

-- ===========================================
-- assert_can_post_in — the rules for putting a thread in a space, home
-- or listed: the space is open, takes the type, and a staff-only space
-- is posted to by staff. One copy, so a listing cannot reach a space a
-- new thread could not.
-- ===========================================
CREATE OR REPLACE FUNCTION forum.assert_can_post_in(
    p_user_id     UUID,
    p_space_id    UUID,
    p_thread_type forum.thread_type
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_allowed forum.thread_type[];
    v_policy  TEXT;
BEGIN
    SELECT allowed_types, post_policy
      INTO v_allowed, v_policy
      FROM forum.spaces
     WHERE id = p_space_id
       AND status = 'active'
         FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'space % not found or inactive', p_space_id;
    END IF;
    IF array_length(v_allowed, 1) IS NOT NULL
       AND NOT (p_thread_type = ANY(v_allowed)) THEN
        RAISE EXCEPTION 'thread_type % not permitted in space %',
            p_thread_type, p_space_id;
    END IF;
    IF v_policy = 'staff' AND NOT forum.has_staff_permission(p_user_id, x'00000005'::int) THEN
        RAISE EXCEPTION 'only staff can post in space %', p_space_id;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION forum.assert_can_post_in(UUID, UUID, forum.thread_type)
    FROM PUBLIC, anon, authenticated;

-- ===========================================
-- apply_thread_listings — make a thread's listings the given spaces.
-- New ones pass assert_can_post_in; ones left out are taken back. A
-- moderator's removal stands: the author can neither revive it nor
-- count it against the cap. The cap only stops growth, so lowering
-- forum.settings never takes a thread out of a space by itself.
-- Callers check who may edit the thread.
-- ===========================================
CREATE OR REPLACE FUNCTION forum.apply_thread_listings(
    p_actor_id  UUID,
    p_thread_id TEXT,
    p_space_ids UUID[]
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_home    UUID;
    v_type    forum.thread_type;
    v_nsfw    BOOLEAN;
    v_wanted  UUID[];
    v_space   UUID;
    v_added   INTEGER := 0;
    v_count   INTEGER;
    v_cap     SMALLINT;
BEGIN
    SELECT space_id, thread_type, nsfw
      INTO v_home, v_type, v_nsfw
      FROM forum.threads
     WHERE id = p_thread_id
       AND status <> 'removed'
         FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % not found', p_thread_id;
    END IF;

    SELECT COALESCE(array_agg(DISTINCT s), '{}'::UUID[])
      INTO v_wanted
      FROM unnest(COALESCE(p_space_ids, '{}'::UUID[])) AS s
     WHERE s IS NOT NULL;

    IF v_home = ANY(v_wanted) THEN
        RAISE EXCEPTION 'a thread is not listed in its own space';
    END IF;
    IF v_nsfw AND array_length(v_wanted, 1) IS NOT NULL THEN
        RAISE EXCEPTION 'an nsfw thread stays in its own space';
    END IF;

    DELETE FROM forum.thread_listings
     WHERE thread_id = p_thread_id
       AND status = 'active'
       AND NOT (space_id = ANY(v_wanted));

    FOREACH v_space IN ARRAY v_wanted LOOP
        IF EXISTS (
            SELECT 1 FROM forum.thread_listings
             WHERE thread_id = p_thread_id AND space_id = v_space
               AND status = 'removed'
        ) THEN
            RAISE EXCEPTION 'thread was taken out of space % by a moderator', v_space;
        END IF;
        IF NOT EXISTS (
            SELECT 1 FROM forum.thread_listings
             WHERE thread_id = p_thread_id AND space_id = v_space
        ) THEN
            PERFORM forum.assert_can_post_in(p_actor_id, v_space, v_type);
            INSERT INTO forum.thread_listings (thread_id, space_id, added_by)
            VALUES (p_thread_id, v_space, p_actor_id);
            v_added := v_added + 1;
        END IF;
    END LOOP;

    IF v_added > 0 THEN
        SELECT max_thread_listings INTO v_cap FROM forum.settings;
        SELECT count(*) INTO v_count
          FROM forum.thread_listings
         WHERE thread_id = p_thread_id AND status = 'active';
        IF v_count > COALESCE(v_cap, 0) THEN
            RAISE EXCEPTION 'a thread can be listed in at most % other spaces', COALESCE(v_cap, 0);
        END IF;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION forum.apply_thread_listings(UUID, TEXT, UUID[])
    FROM PUBLIC, anon, authenticated;

-- ===========================================
-- service_set_thread_listings — the author, or staff, sets the spaces a
-- thread is listed in beyond its home, at any time after posting.
-- ===========================================
CREATE OR REPLACE FUNCTION forum.service_set_thread_listings(
    p_actor_id  UUID,
    p_thread_id TEXT,
    p_space_ids UUID[]
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_author UUID;
BEGIN
    IF forum.is_user_banned(p_actor_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    SELECT author_id INTO v_author
      FROM forum.threads
     WHERE id = p_thread_id
       AND status <> 'removed';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % not found', p_thread_id;
    END IF;
    IF v_author <> p_actor_id AND NOT forum.has_staff_permission(p_actor_id, x'00001002'::int) THEN
        RAISE EXCEPTION 'only the author or staff can change where thread % is listed', p_thread_id;
    END IF;

    PERFORM forum.apply_thread_listings(p_actor_id, p_thread_id, p_space_ids);
END;
$$;

REVOKE ALL ON FUNCTION forum.service_set_thread_listings(UUID, TEXT, UUID[])
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_set_thread_listings(UUID, TEXT, UUID[])
    TO service_role;

-- ===========================================
-- service_unlist_thread / service_relist_thread — staff, or a moderator
-- of the space, takes a thread out of a space it is listed in or puts
-- it back. Logged as moderation actions on the thread, with the space
-- in the metadata.
-- ===========================================
CREATE OR REPLACE FUNCTION forum.service_unlist_thread(
    p_moderator_id UUID,
    p_thread_id    TEXT,
    p_space_id     UUID,
    p_reason       TEXT DEFAULT NULL
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT forum.has_staff_permission(p_moderator_id, x'00001002'::int) AND NOT EXISTS (
        SELECT 1 FROM forum.spaces
         WHERE id = p_space_id AND p_moderator_id = ANY(moderator_ids)
    ) THEN
        RAISE EXCEPTION 'only staff or a moderator of space % can unlist a thread there', p_space_id;
    END IF;

    UPDATE forum.thread_listings
       SET status = 'removed', removed_by = p_moderator_id, removed_at = NOW()
     WHERE thread_id = p_thread_id
       AND space_id = p_space_id
       AND status = 'active';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % is not listed in space %', p_thread_id, p_space_id;
    END IF;

    INSERT INTO forum.moderation_actions (
        moderator_id, kind, target_kind, target_id, reason, metadata_json
    ) VALUES (
        p_moderator_id, 'thread_unlist', 'thread', p_thread_id, p_reason,
        jsonb_build_object('space_id', p_space_id)
    );
END;
$$;

REVOKE ALL ON FUNCTION forum.service_unlist_thread(UUID, TEXT, UUID, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_unlist_thread(UUID, TEXT, UUID, TEXT)
    TO service_role;

CREATE OR REPLACE FUNCTION forum.service_relist_thread(
    p_moderator_id UUID,
    p_thread_id    TEXT,
    p_space_id     UUID,
    p_reason       TEXT DEFAULT NULL
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF NOT forum.has_staff_permission(p_moderator_id, x'00001002'::int) AND NOT EXISTS (
        SELECT 1 FROM forum.spaces
         WHERE id = p_space_id AND p_moderator_id = ANY(moderator_ids)
    ) THEN
        RAISE EXCEPTION 'only staff or a moderator of space % can relist a thread there', p_space_id;
    END IF;

    UPDATE forum.thread_listings
       SET status = 'active', removed_by = NULL, removed_at = NULL
     WHERE thread_id = p_thread_id
       AND space_id = p_space_id
       AND status = 'removed';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % was not taken out of space %', p_thread_id, p_space_id;
    END IF;

    INSERT INTO forum.moderation_actions (
        moderator_id, kind, target_kind, target_id, reason, metadata_json
    ) VALUES (
        p_moderator_id, 'thread_relist', 'thread', p_thread_id, p_reason,
        jsonb_build_object('space_id', p_space_id)
    );
END;
$$;

REVOKE ALL ON FUNCTION forum.service_relist_thread(UUID, TEXT, UUID, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_relist_thread(UUID, TEXT, UUID, TEXT)
    TO service_role;

DROP FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ);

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

DROP FUNCTION forum.service_fetch_feed(UUID, INTEGER, forum.thread_type, TEXT, TEXT, INTEGER, BOOLEAN);

CREATE OR REPLACE FUNCTION forum.service_fetch_feed(
    p_space_id      UUID    DEFAULT NULL,
    p_tag_id        INTEGER DEFAULT NULL,
    p_thread_type   forum.thread_type DEFAULT NULL,
    p_sort          TEXT    DEFAULT 'hot',
    p_cursor        TEXT    DEFAULT NULL,
    p_limit         INTEGER DEFAULT 25,
    p_include_nsfw  BOOLEAN DEFAULT FALSE
)
RETURNS TABLE (
    id                  TEXT,
    title               TEXT,
    body                TEXT,
    author_id           UUID,
    space_id            UUID,
    thread_type         forum.thread_type,
    type_data           JSONB,
    status              forum.thread_status,
    comment_count       INTEGER,
    view_count          BIGINT,
    score               BIGINT,
    upvote_count        BIGINT,
    downvote_count      BIGINT,
    last_activity_at    TIMESTAMPTZ,
    created_at          TIMESTAMPTZ,
    nsfw                BOOLEAN,
    pinned              BOOLEAN,
    slug                TEXT,
    hot_rank            DOUBLE PRECISION,
    listed              BOOLEAN
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '2s'
AS $$
DECLARE
    v_limit       INTEGER;
    v_sort        TEXT;
    v_cursor_key  TEXT;
    v_cursor_id   TEXT;
    v_cur_score   BIGINT;
    v_cur_hot     DOUBLE PRECISION;
    v_cur_ts      TIMESTAMPTZ;
BEGIN
    v_limit := GREATEST(1, LEAST(COALESCE(p_limit, 25), 100));
    v_sort  := COALESCE(p_sort, 'new');
    IF v_sort NOT IN ('hot', 'top', 'new', 'bump') THEN
        v_sort := 'new';
    END IF;

    -- Cursor format: "<sort_key>|<id>". hot_rank is returned so a hot
    -- feed can page as the others do.
    IF p_cursor IS NOT NULL THEN
        v_cursor_key := split_part(p_cursor, '|', 1);
        v_cursor_id  := split_part(p_cursor, '|', 2);
        IF v_cursor_id = '' THEN
            RAISE EXCEPTION 'malformed cursor: %', p_cursor;
        END IF;

        IF v_sort = 'top' THEN
            v_cur_score := v_cursor_key::BIGINT;
        ELSIF v_sort = 'hot' THEN
            v_cur_hot := v_cursor_key::DOUBLE PRECISION;
        ELSIF v_sort IN ('new', 'bump') THEN
            v_cur_ts := v_cursor_key::TIMESTAMPTZ;
        END IF;
    END IF;

    -- A space's feed is its own threads plus those listed into it. Each
    -- half is ordered and limited on its own, so the home half keeps its
    -- idx_threads_feed_* index and only the listed half is sorted, and
    -- that half is as small as the listings into one space. Without a
    -- space (the front page, a tag) a thread appears once, at home.
    IF v_sort = 'new' THEN
        RETURN QUERY
        SELECT u.id, u.title, u.body, u.author_id, u.space_id, u.thread_type,
           u.type_data, u.status, u.comment_count, u.view_count,
           u.score, u.upvote_count, u.downvote_count,
           u.last_activity_at, u.created_at, u.nsfw, u.pinned, u.slug,
           u.hot_rank, u.listed
          FROM (
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug,
               t.hot_rank, FALSE AS listed
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id IS NULL OR t.space_id = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.created_at, t.id) < (v_cur_ts, v_cursor_id))
         ORDER BY t.created_at DESC, t.id DESC
         LIMIT v_limit)
        UNION ALL
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, l.pinned, t.slug,
               t.hot_rank, TRUE AS listed
          FROM forum.thread_listings l
          JOIN forum.threads t ON t.id = l.thread_id
         WHERE p_space_id IS NOT NULL
           AND l.space_id = p_space_id
           AND l.status = 'active'
           AND t.status = 'active'
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.created_at, t.id) < (v_cur_ts, v_cursor_id))
         ORDER BY t.created_at DESC, t.id DESC
         LIMIT v_limit)
          ) u
         ORDER BY u.created_at DESC, u.id DESC
         LIMIT v_limit;

    ELSIF v_sort = 'bump' THEN
        RETURN QUERY
        SELECT u.id, u.title, u.body, u.author_id, u.space_id, u.thread_type,
           u.type_data, u.status, u.comment_count, u.view_count,
           u.score, u.upvote_count, u.downvote_count,
           u.last_activity_at, u.created_at, u.nsfw, u.pinned, u.slug,
           u.hot_rank, u.listed
          FROM (
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug,
               t.hot_rank, FALSE AS listed
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id IS NULL OR t.space_id = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.last_activity_at, t.id) < (v_cur_ts, v_cursor_id))
         ORDER BY t.last_activity_at DESC, t.id DESC
         LIMIT v_limit)
        UNION ALL
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, l.pinned, t.slug,
               t.hot_rank, TRUE AS listed
          FROM forum.thread_listings l
          JOIN forum.threads t ON t.id = l.thread_id
         WHERE p_space_id IS NOT NULL
           AND l.space_id = p_space_id
           AND l.status = 'active'
           AND t.status = 'active'
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.last_activity_at, t.id) < (v_cur_ts, v_cursor_id))
         ORDER BY t.last_activity_at DESC, t.id DESC
         LIMIT v_limit)
          ) u
         ORDER BY u.last_activity_at DESC, u.id DESC
         LIMIT v_limit;

    ELSIF v_sort = 'top' THEN
        RETURN QUERY
        SELECT u.id, u.title, u.body, u.author_id, u.space_id, u.thread_type,
           u.type_data, u.status, u.comment_count, u.view_count,
           u.score, u.upvote_count, u.downvote_count,
           u.last_activity_at, u.created_at, u.nsfw, u.pinned, u.slug,
           u.hot_rank, u.listed
          FROM (
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug,
               t.hot_rank, FALSE AS listed
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id IS NULL OR t.space_id = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.score, t.id) < (v_cur_score, v_cursor_id))
         ORDER BY t.score DESC, t.id DESC
         LIMIT v_limit)
        UNION ALL
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, l.pinned, t.slug,
               t.hot_rank, TRUE AS listed
          FROM forum.thread_listings l
          JOIN forum.threads t ON t.id = l.thread_id
         WHERE p_space_id IS NOT NULL
           AND l.space_id = p_space_id
           AND l.status = 'active'
           AND t.status = 'active'
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.score, t.id) < (v_cur_score, v_cursor_id))
         ORDER BY t.score DESC, t.id DESC
         LIMIT v_limit)
          ) u
         ORDER BY u.score DESC, u.id DESC
         LIMIT v_limit;

    ELSE  -- 'hot' default
        RETURN QUERY
        SELECT u.id, u.title, u.body, u.author_id, u.space_id, u.thread_type,
           u.type_data, u.status, u.comment_count, u.view_count,
           u.score, u.upvote_count, u.downvote_count,
           u.last_activity_at, u.created_at, u.nsfw, u.pinned, u.slug,
           u.hot_rank, u.listed
          FROM (
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug,
               t.hot_rank, FALSE AS listed
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id IS NULL OR t.space_id = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.hot_rank, t.id) < (v_cur_hot, v_cursor_id))
         ORDER BY t.hot_rank DESC, t.id DESC
         LIMIT v_limit)
        UNION ALL
        (SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, l.pinned, t.slug,
               t.hot_rank, TRUE AS listed
          FROM forum.thread_listings l
          JOIN forum.threads t ON t.id = l.thread_id
         WHERE p_space_id IS NOT NULL
           AND l.space_id = p_space_id
           AND l.status = 'active'
           AND t.status = 'active'
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.hot_rank, t.id) < (v_cur_hot, v_cursor_id))
         ORDER BY t.hot_rank DESC, t.id DESC
         LIMIT v_limit)
          ) u
         ORDER BY u.hot_rank DESC, u.id DESC
         LIMIT v_limit;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_fetch_feed(UUID, INTEGER, forum.thread_type, TEXT, TEXT, INTEGER, BOOLEAN)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_fetch_feed(UUID, INTEGER, forum.thread_type, TEXT, TEXT, INTEGER, BOOLEAN)
    TO service_role;

NOTIFY pgrst, 'reload schema';

-- migrate:down

DROP FUNCTION forum.service_fetch_feed(UUID, INTEGER, forum.thread_type, TEXT, TEXT, INTEGER, BOOLEAN);

CREATE OR REPLACE FUNCTION forum.service_fetch_feed(
    p_space_id      UUID    DEFAULT NULL,
    p_tag_id        INTEGER DEFAULT NULL,
    p_thread_type   forum.thread_type DEFAULT NULL,
    p_sort          TEXT    DEFAULT 'hot',
    p_cursor        TEXT    DEFAULT NULL,
    p_limit         INTEGER DEFAULT 25,
    p_include_nsfw  BOOLEAN DEFAULT FALSE
)
RETURNS TABLE (
    id                  TEXT,
    title               TEXT,
    body                TEXT,
    author_id           UUID,
    space_id            UUID,
    thread_type         forum.thread_type,
    type_data           JSONB,
    status              forum.thread_status,
    comment_count       INTEGER,
    view_count          BIGINT,
    score               BIGINT,
    upvote_count        BIGINT,
    downvote_count      BIGINT,
    last_activity_at    TIMESTAMPTZ,
    created_at          TIMESTAMPTZ,
    nsfw                BOOLEAN,
    pinned              BOOLEAN,
    slug                TEXT
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '2s'
AS $$
DECLARE
    v_limit       INTEGER;
    v_sort        TEXT;
    v_cursor_key  TEXT;
    v_cursor_id   TEXT;
    v_cur_score   BIGINT;
    v_cur_hot     DOUBLE PRECISION;
    v_cur_ts      TIMESTAMPTZ;
BEGIN
    v_limit := GREATEST(1, LEAST(COALESCE(p_limit, 25), 100));
    v_sort  := COALESCE(p_sort, 'new');
    IF v_sort NOT IN ('hot', 'top', 'new', 'bump') THEN
        v_sort := 'new';
    END IF;

    -- Cursor format: "<sort_key>|<id>". Only the four supported sort
    -- modes carry cursors; rising / controversial would need a
    -- recompute-stable score and are deferred.
    IF p_cursor IS NOT NULL THEN
        v_cursor_key := split_part(p_cursor, '|', 1);
        v_cursor_id  := split_part(p_cursor, '|', 2);
        IF v_cursor_id = '' THEN
            RAISE EXCEPTION 'malformed cursor: %', p_cursor;
        END IF;

        IF v_sort = 'top' THEN
            v_cur_score := v_cursor_key::BIGINT;
        ELSIF v_sort = 'hot' THEN
            v_cur_hot := v_cursor_key::DOUBLE PRECISION;
        ELSIF v_sort IN ('new', 'bump') THEN
            v_cur_ts := v_cursor_key::TIMESTAMPTZ;
        END IF;
    END IF;

    -- Per-sort RETURN QUERY branches let the planner pick the matching
    -- partial index (idx_threads_feed_*) instead of CASE-wrapping the
    -- ORDER BY which prevents index ordering.
    IF v_sort = 'new' THEN
        RETURN QUERY
        SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id    IS NULL OR t.space_id    = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.created_at, t.id) < (v_cur_ts, v_cursor_id))
         ORDER BY t.created_at DESC, t.id DESC
         LIMIT v_limit;

    ELSIF v_sort = 'bump' THEN
        RETURN QUERY
        SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id    IS NULL OR t.space_id    = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.last_activity_at, t.id) < (v_cur_ts, v_cursor_id))
         ORDER BY t.last_activity_at DESC, t.id DESC
         LIMIT v_limit;

    ELSIF v_sort = 'top' THEN
        RETURN QUERY
        SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id    IS NULL OR t.space_id    = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.score, t.id) < (v_cur_score, v_cursor_id))
         ORDER BY t.score DESC, t.id DESC
         LIMIT v_limit;

    ELSE  -- 'hot' default
        RETURN QUERY
        SELECT t.id, t.title, t.body, t.author_id, t.space_id, t.thread_type,
               t.type_data, t.status, t.comment_count, t.view_count,
               t.score, t.upvote_count, t.downvote_count,
               t.last_activity_at, t.created_at, t.nsfw, t.pinned, t.slug
          FROM forum.threads t
         WHERE t.status = 'active'
           AND (p_space_id    IS NULL OR t.space_id    = p_space_id)
           AND (p_thread_type IS NULL OR t.thread_type = p_thread_type)
           AND (p_include_nsfw OR NOT t.nsfw)
           AND (p_tag_id IS NULL OR EXISTS (
                SELECT 1 FROM forum.thread_tags_resolved r
                 WHERE r.thread_id = t.id AND r.tag_id = p_tag_id))
           AND (p_cursor IS NULL OR (t.hot_rank, t.id) < (v_cur_hot, v_cursor_id))
         ORDER BY t.hot_rank DESC, t.id DESC
         LIMIT v_limit;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_fetch_feed(UUID, INTEGER, forum.thread_type, TEXT, TEXT, INTEGER, BOOLEAN)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_fetch_feed(UUID, INTEGER, forum.thread_type, TEXT, TEXT, INTEGER, BOOLEAN)
    TO service_role;

DROP FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ, UUID[]);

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
    p_scheduled_at  TIMESTAMPTZ DEFAULT NULL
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
    v_allowed       forum.thread_type[];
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

    SELECT allowed_types
      INTO v_allowed
      FROM forum.spaces
     WHERE id = p_space_id
       AND status = 'active'
         FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'space % not found or inactive', p_space_id;
    END IF;
    IF array_length(v_allowed, 1) IS NOT NULL
       AND NOT (p_thread_type = ANY(v_allowed)) THEN
        RAISE EXCEPTION 'thread_type % not permitted in space %',
            p_thread_type, p_space_id;
    END IF;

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

    RETURN v_thread_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_create_thread(UUID, UUID, TEXT, TEXT, forum.thread_type, JSONB, INTEGER[], TEXT, BOOLEAN, TEXT, TIMESTAMPTZ)
    TO service_role;

DROP FUNCTION forum.service_relist_thread(UUID, TEXT, UUID, TEXT);
DROP FUNCTION forum.service_unlist_thread(UUID, TEXT, UUID, TEXT);
DROP FUNCTION forum.service_set_thread_listings(UUID, TEXT, UUID[]);
DROP FUNCTION forum.apply_thread_listings(UUID, TEXT, UUID[]);
DROP FUNCTION forum.assert_can_post_in(UUID, UUID, forum.thread_type);

DROP TRIGGER threads_moved_drop_listing ON forum.threads;
DROP FUNCTION forum.thread_moved_drop_listing();
DROP TABLE forum.thread_listings;
DROP FUNCTION forum.thread_listing_not_home();

ALTER TABLE forum.spaces DROP COLUMN post_policy;

DROP TABLE forum.settings;

NOTIFY pgrst, 'reload schema';
