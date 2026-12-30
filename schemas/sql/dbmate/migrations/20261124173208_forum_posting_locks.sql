-- migrate:up

-- ============================================================
-- FORUM — two people post, or reply, at the same moment.
--
-- Each took a shared lock on the row and then updated its count, so
-- two at once waited on each other and one failed as a deadlock.
-- A post now takes the lock its foreign key takes anyway, which an
-- update of the count does not conflict with and a burial does. A
-- reply takes the lock its update needs, so replies to one thread
-- queue and still see it being locked.
--
-- Source of truth: schemas/sql/schema/forum/forum_rpcs.sql
-- Depends on: 20261124163453_forum_thread_ids
-- ============================================================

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
         FOR KEY SHARE;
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

CREATE OR REPLACE FUNCTION forum.service_create_comment(
    p_author_id         UUID,
    p_thread_id         TEXT,
    p_body              TEXT,
    p_parent_comment_id TEXT DEFAULT NULL,
    p_quoted_comment_id TEXT DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_comment_id    TEXT;
    v_depth         INTEGER := 0;
    v_thread_author UUID;
    v_parent_author UUID;
BEGIN
    IF forum.is_user_banned(p_author_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    PERFORM forum.assert_user_has_username(p_author_id);

    IF p_body IS NULL OR length(p_body) < 1 OR length(p_body) > 20000 THEN
        RAISE EXCEPTION 'invalid comment body length';
    END IF;

    PERFORM 1
      FROM forum.threads
     WHERE id = p_thread_id
           FOR NO KEY UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % not found', p_thread_id;
    END IF;
    IF EXISTS (
        SELECT 1
          FROM forum.threads
         WHERE id = p_thread_id
           AND (locked = TRUE OR status <> 'active')
    ) THEN
        RAISE EXCEPTION 'thread % is not accepting comments', p_thread_id;
    END IF;

    PERFORM forum.service_ensure_user_profile(p_author_id);

    IF p_parent_comment_id IS NOT NULL THEN
        SELECT depth + 1, author_id
          INTO v_depth, v_parent_author
          FROM forum.comments
         WHERE id = p_parent_comment_id
           AND thread_id = p_thread_id
           AND status = 'active';
        IF v_depth IS NULL THEN
            RAISE EXCEPTION 'parent comment % not found in thread %',
                p_parent_comment_id, p_thread_id;
        END IF;
        IF v_depth > 5 THEN
            RAISE EXCEPTION 'comment depth % exceeds max (5)', v_depth;
        END IF;
    END IF;

    INSERT INTO forum.comments (
        body, author_id, thread_id, parent_comment_id,
        quoted_comment_id, depth, status
    )
    VALUES (
        p_body, p_author_id, p_thread_id, p_parent_comment_id,
        p_quoted_comment_id, v_depth, 'active'
    )
    RETURNING id INTO v_comment_id;

    UPDATE forum.threads
       SET comment_count = comment_count + 1,
           last_activity_at = NOW()
     WHERE id = p_thread_id
     RETURNING author_id INTO v_thread_author;

    UPDATE forum.forum_user_profiles
       SET comment_count = comment_count + 1,
           last_active_at = NOW()
     WHERE user_id = p_author_id;

    IF v_parent_author IS NOT NULL AND v_parent_author <> p_author_id THEN
        INSERT INTO forum.notifications (recipient_id, kind, actor_id, target_kind, target_id)
             VALUES (v_parent_author, 'reply', p_author_id, 'comment', v_comment_id)
        ON CONFLICT DO NOTHING;
    ELSIF v_thread_author IS NOT NULL AND v_thread_author <> p_author_id THEN
        INSERT INTO forum.notifications (recipient_id, kind, actor_id, target_kind, target_id)
             VALUES (v_thread_author, 'thread_reply', p_author_id, 'comment', v_comment_id)
        ON CONFLICT DO NOTHING;
    END IF;

    INSERT INTO forum.notifications (recipient_id, kind, actor_id, target_kind, target_id)
    SELECT ts.user_id, 'thread_update', p_author_id, 'thread', p_thread_id
      FROM forum.thread_subscriptions ts
     WHERE ts.thread_id = p_thread_id
       AND ts.user_id <> p_author_id
       AND ts.user_id IS DISTINCT FROM v_parent_author
       AND ts.user_id IS DISTINCT FROM v_thread_author
    ON CONFLICT DO NOTHING;

    RETURN v_comment_id;
END;
$$;

-- migrate:down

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

CREATE OR REPLACE FUNCTION forum.service_create_comment(
    p_author_id         UUID,
    p_thread_id         TEXT,
    p_body              TEXT,
    p_parent_comment_id TEXT DEFAULT NULL,
    p_quoted_comment_id TEXT DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_comment_id    TEXT;
    v_depth         INTEGER := 0;
    v_thread_author UUID;
    v_parent_author UUID;
BEGIN
    IF forum.is_user_banned(p_author_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    PERFORM forum.assert_user_has_username(p_author_id);

    IF p_body IS NULL OR length(p_body) < 1 OR length(p_body) > 20000 THEN
        RAISE EXCEPTION 'invalid comment body length';
    END IF;

    PERFORM 1
      FROM forum.threads
     WHERE id = p_thread_id
           FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % not found', p_thread_id;
    END IF;
    IF EXISTS (
        SELECT 1
          FROM forum.threads
         WHERE id = p_thread_id
           AND (locked = TRUE OR status <> 'active')
    ) THEN
        RAISE EXCEPTION 'thread % is not accepting comments', p_thread_id;
    END IF;

    PERFORM forum.service_ensure_user_profile(p_author_id);

    IF p_parent_comment_id IS NOT NULL THEN
        SELECT depth + 1, author_id
          INTO v_depth, v_parent_author
          FROM forum.comments
         WHERE id = p_parent_comment_id
           AND thread_id = p_thread_id
           AND status = 'active';
        IF v_depth IS NULL THEN
            RAISE EXCEPTION 'parent comment % not found in thread %',
                p_parent_comment_id, p_thread_id;
        END IF;
        IF v_depth > 5 THEN
            RAISE EXCEPTION 'comment depth % exceeds max (5)', v_depth;
        END IF;
    END IF;

    INSERT INTO forum.comments (
        body, author_id, thread_id, parent_comment_id,
        quoted_comment_id, depth, status
    )
    VALUES (
        p_body, p_author_id, p_thread_id, p_parent_comment_id,
        p_quoted_comment_id, v_depth, 'active'
    )
    RETURNING id INTO v_comment_id;

    UPDATE forum.threads
       SET comment_count = comment_count + 1,
           last_activity_at = NOW()
     WHERE id = p_thread_id
     RETURNING author_id INTO v_thread_author;

    UPDATE forum.forum_user_profiles
       SET comment_count = comment_count + 1,
           last_active_at = NOW()
     WHERE user_id = p_author_id;

    IF v_parent_author IS NOT NULL AND v_parent_author <> p_author_id THEN
        INSERT INTO forum.notifications (recipient_id, kind, actor_id, target_kind, target_id)
             VALUES (v_parent_author, 'reply', p_author_id, 'comment', v_comment_id)
        ON CONFLICT DO NOTHING;
    ELSIF v_thread_author IS NOT NULL AND v_thread_author <> p_author_id THEN
        INSERT INTO forum.notifications (recipient_id, kind, actor_id, target_kind, target_id)
             VALUES (v_thread_author, 'thread_reply', p_author_id, 'comment', v_comment_id)
        ON CONFLICT DO NOTHING;
    END IF;

    INSERT INTO forum.notifications (recipient_id, kind, actor_id, target_kind, target_id)
    SELECT ts.user_id, 'thread_update', p_author_id, 'thread', p_thread_id
      FROM forum.thread_subscriptions ts
     WHERE ts.thread_id = p_thread_id
       AND ts.user_id <> p_author_id
       AND ts.user_id IS DISTINCT FROM v_parent_author
       AND ts.user_id IS DISTINCT FROM v_thread_author
    ON CONFLICT DO NOTHING;

    RETURN v_comment_id;
END;
$$;
