-- migrate:up

-- A vote taken back comes off the counters it was added to, and removing a draft
-- comment leaves the thread's count alone (#136 item 12).
SET LOCAL lock_timeout = '5s';

CREATE OR REPLACE FUNCTION forum.service_cast_thread_vote(
    p_user_id   UUID,
    p_thread_id TEXT,
    p_direction forum.vote_direction
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_old           forum.vote_direction;
    v_delta_up      INTEGER := 0;
    v_delta_down    INTEGER := 0;
    v_thread_author UUID;
BEGIN
    IF forum.is_user_banned(p_user_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    -- Item 6: per-(thread, voter) advisory lock so concurrent vote flips
    -- serialize and counter deltas stay coherent.
    PERFORM pg_advisory_xact_lock(hashtextextended(
        'forum.thread_vote:' || p_thread_id || ':' || p_user_id::TEXT, 0));

    PERFORM 1
      FROM forum.threads
     WHERE id = p_thread_id
       AND status = 'active';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % not votable', p_thread_id;
    END IF;

    PERFORM forum.service_ensure_user_profile(p_user_id);

    SELECT direction
      INTO v_old
      FROM forum.thread_votes
     WHERE thread_id = p_thread_id AND voter_id = p_user_id
         FOR UPDATE;

    IF v_old = 'up'   THEN v_delta_up := v_delta_up - 1; END IF;
    IF v_old = 'down' THEN v_delta_down := v_delta_down - 1; END IF;
    IF p_direction = 'up'   THEN v_delta_up := v_delta_up + 1; END IF;
    IF p_direction = 'down' THEN v_delta_down := v_delta_down + 1; END IF;

    -- Item 6: clearing deletes the row instead of leaving a 'cleared' tombstone.
    IF p_direction = 'cleared' THEN
        DELETE FROM forum.thread_votes
         WHERE thread_id = p_thread_id AND voter_id = p_user_id;
    ELSE
        INSERT INTO forum.thread_votes (thread_id, voter_id, direction)
             VALUES (p_thread_id, p_user_id, p_direction)
        ON CONFLICT (thread_id, voter_id)
        DO UPDATE SET direction  = EXCLUDED.direction,
                      updated_at = NOW();
    END IF;

    UPDATE forum.threads
       SET upvote_count   = upvote_count + v_delta_up,
           downvote_count = downvote_count + v_delta_down,
           score          = score + v_delta_up - v_delta_down,
           last_activity_at = NOW()
     WHERE id = p_thread_id
     RETURNING author_id INTO v_thread_author;

    UPDATE forum.forum_user_profiles
       SET upvotes_given   = GREATEST(upvotes_given + v_delta_up, 0),
           downvotes_given = GREATEST(downvotes_given + v_delta_down, 0),
           last_active_at  = NOW()
     WHERE user_id = p_user_id;

    IF v_thread_author IS NOT NULL AND v_thread_author <> p_user_id THEN
        UPDATE forum.forum_user_profiles
           SET upvotes_received   = GREATEST(upvotes_received + v_delta_up, 0),
               downvotes_received = GREATEST(downvotes_received + v_delta_down, 0),
               karma              = karma + v_delta_up - v_delta_down
         WHERE user_id = v_thread_author;
    END IF;

    RETURN p_direction::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_cast_thread_vote(UUID, TEXT, forum.vote_direction)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_cast_thread_vote(UUID, TEXT, forum.vote_direction)
    TO service_role;

CREATE OR REPLACE FUNCTION forum.service_cast_comment_vote(
    p_user_id    UUID,
    p_comment_id TEXT,
    p_direction  forum.vote_direction
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_old            forum.vote_direction;
    v_delta_up       INTEGER := 0;
    v_delta_down     INTEGER := 0;
    v_comment_author UUID;
BEGIN
    IF forum.is_user_banned(p_user_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended(
        'forum.comment_vote:' || p_comment_id || ':' || p_user_id::TEXT, 0));

    PERFORM 1
      FROM forum.comments
     WHERE id = p_comment_id
       AND status = 'active';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'comment % not votable', p_comment_id;
    END IF;

    PERFORM forum.service_ensure_user_profile(p_user_id);

    SELECT direction
      INTO v_old
      FROM forum.comment_votes
     WHERE comment_id = p_comment_id AND voter_id = p_user_id
         FOR UPDATE;

    IF v_old = 'up'   THEN v_delta_up := v_delta_up - 1; END IF;
    IF v_old = 'down' THEN v_delta_down := v_delta_down - 1; END IF;
    IF p_direction = 'up'   THEN v_delta_up := v_delta_up + 1; END IF;
    IF p_direction = 'down' THEN v_delta_down := v_delta_down + 1; END IF;

    IF p_direction = 'cleared' THEN
        DELETE FROM forum.comment_votes
         WHERE comment_id = p_comment_id AND voter_id = p_user_id;
    ELSE
        INSERT INTO forum.comment_votes (comment_id, voter_id, direction)
             VALUES (p_comment_id, p_user_id, p_direction)
        ON CONFLICT (comment_id, voter_id)
        DO UPDATE SET direction  = EXCLUDED.direction,
                      updated_at = NOW();
    END IF;

    UPDATE forum.comments
       SET upvote_count   = upvote_count + v_delta_up,
           downvote_count = downvote_count + v_delta_down,
           score          = score + v_delta_up - v_delta_down
     WHERE id = p_comment_id
     RETURNING author_id INTO v_comment_author;

    UPDATE forum.forum_user_profiles
       SET upvotes_given   = GREATEST(upvotes_given + v_delta_up, 0),
           downvotes_given = GREATEST(downvotes_given + v_delta_down, 0),
           last_active_at  = NOW()
     WHERE user_id = p_user_id;

    IF v_comment_author IS NOT NULL AND v_comment_author <> p_user_id THEN
        UPDATE forum.forum_user_profiles
           SET upvotes_received   = GREATEST(upvotes_received + v_delta_up, 0),
               downvotes_received = GREATEST(downvotes_received + v_delta_down, 0),
               karma              = karma + v_delta_up - v_delta_down
         WHERE user_id = v_comment_author;
    END IF;

    RETURN p_direction::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_cast_comment_vote(UUID, TEXT, forum.vote_direction)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_cast_comment_vote(UUID, TEXT, forum.vote_direction)
    TO service_role;

CREATE OR REPLACE FUNCTION forum.service_record_moderation(
    p_moderator_id   UUID,
    p_kind           forum.moderation_action_kind,
    p_target_kind    forum.target_kind,
    p_target_id      TEXT,
    p_reason         TEXT DEFAULT NULL,
    p_metadata_json  JSONB DEFAULT NULL,
    p_correlation_id TEXT DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_action_id    TEXT;
    v_canonical    INTEGER;
    v_old_space    UUID;
    v_old_status   forum.thread_status;
    v_thread_space UUID;
    v_comment_thread TEXT;
    v_comment_status forum.comment_status;
    v_kind_text    TEXT;
BEGIN
    IF NOT forum.has_staff_permission(p_moderator_id, x'00001002'::int) THEN
        RAISE EXCEPTION 'only staff can record a moderation action';
    END IF;

    -- Reject obvious mismatches (comment_remove against a thread, etc).
    -- Cheaper than discovering the same in a per-branch UPDATE that
    -- silently zero-rows.
    v_kind_text := p_kind::TEXT;
    IF v_kind_text LIKE 'thread_%'  AND p_target_kind <> 'thread'  THEN
        RAISE EXCEPTION 'kind % requires target_kind=thread (got %)',  p_kind, p_target_kind;
    END IF;
    IF v_kind_text LIKE 'comment_%' AND p_target_kind <> 'comment' THEN
        RAISE EXCEPTION 'kind % requires target_kind=comment (got %)', p_kind, p_target_kind;
    END IF;
    IF v_kind_text LIKE 'user_%'    AND p_target_kind <> 'user'    THEN
        RAISE EXCEPTION 'kind % requires target_kind=user (got %)',    p_kind, p_target_kind;
    END IF;

    INSERT INTO forum.moderation_actions (
        moderator_id, kind, target_kind, target_id, reason,
        metadata_json, correlation_id
    )
    VALUES (
        p_moderator_id, p_kind, p_target_kind, p_target_id, p_reason,
        p_metadata_json, p_correlation_id
    )
    RETURNING id INTO v_action_id;

    CASE p_kind
        WHEN 'thread_lock' THEN
            UPDATE forum.threads SET status = 'locked', locked = TRUE
             WHERE id = p_target_id AND status <> 'removed';
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not lockable', p_target_id;
            END IF;
        WHEN 'thread_unlock' THEN
            UPDATE forum.threads SET status = 'active', locked = FALSE
             WHERE id = p_target_id AND status = 'locked';
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not unlockable', p_target_id;
            END IF;
        WHEN 'thread_remove'  THEN
            -- Decrement space.thread_count only on the active→removed
            -- edge so repeated remove calls don't drift the counter.
            UPDATE forum.threads
               SET status = 'removed'
             WHERE id = p_target_id
               AND status <> 'removed'
            RETURNING space_id INTO v_thread_space;
            IF FOUND THEN
                UPDATE forum.spaces
                   SET thread_count = GREATEST(thread_count - 1, 0),
                       updated_at   = NOW()
                 WHERE id = v_thread_space;
            END IF;
        WHEN 'thread_restore' THEN
            UPDATE forum.threads
               SET status = 'active'
             WHERE id = p_target_id
               AND status = 'removed'
            RETURNING space_id INTO v_thread_space;
            IF FOUND THEN
                UPDATE forum.spaces
                   SET thread_count = thread_count + 1,
                       updated_at   = NOW()
                 WHERE id = v_thread_space;
            END IF;
        WHEN 'thread_pin' THEN
            UPDATE forum.threads SET pinned = TRUE  WHERE id = p_target_id;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not found for pin', p_target_id;
            END IF;
        WHEN 'thread_unpin' THEN
            UPDATE forum.threads SET pinned = FALSE WHERE id = p_target_id;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not found for unpin', p_target_id;
            END IF;
        WHEN 'thread_move'    THEN
            IF p_metadata_json ? 'space_id' THEN
                UPDATE forum.threads
                   SET space_id = (p_metadata_json->>'space_id')::UUID
                 WHERE id = p_target_id
                RETURNING space_id INTO v_thread_space;
                -- Bump destination + decrement source to keep
                -- per-space thread_count accurate.
                IF FOUND AND p_metadata_json ? 'from_space_id' THEN
                    v_old_space := (p_metadata_json->>'from_space_id')::UUID;
                    UPDATE forum.spaces SET thread_count = GREATEST(thread_count - 1, 0)
                     WHERE id = v_old_space;
                    UPDATE forum.spaces SET thread_count = thread_count + 1
                     WHERE id = v_thread_space;
                END IF;
            END IF;
        WHEN 'comment_remove'  THEN
            SELECT thread_id, status
              INTO v_comment_thread, v_comment_status
              FROM forum.comments
             WHERE id = p_target_id
               AND status <> 'removed'
               FOR UPDATE;
            UPDATE forum.comments
               SET status = 'removed'
             WHERE id = p_target_id
               AND status <> 'removed';
            -- A draft was never counted.
            IF FOUND AND v_comment_status <> 'draft' THEN
                UPDATE forum.threads
                   SET comment_count = GREATEST(comment_count - 1, 0)
                 WHERE id = v_comment_thread;
            END IF;
        WHEN 'comment_restore' THEN
            UPDATE forum.comments
               SET status = 'active'
             WHERE id = p_target_id
               AND status = 'removed'
            RETURNING thread_id INTO v_comment_thread;
            IF FOUND THEN
                UPDATE forum.threads
                   SET comment_count = comment_count + 1
                 WHERE id = v_comment_thread;
            END IF;
        WHEN 'user_ban' THEN
            UPDATE forum.forum_user_profiles
               SET is_banned = TRUE,
                   ban_reason = COALESCE(p_reason, ban_reason),
                   ban_expires_at = NULLIF(p_metadata_json->>'expires_at','')::TIMESTAMPTZ
             WHERE user_id = p_target_id::UUID;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'forum profile for user % not found', p_target_id;
            END IF;
        WHEN 'user_unban' THEN
            UPDATE forum.forum_user_profiles
               SET is_banned = FALSE, ban_reason = NULL, ban_expires_at = NULL
             WHERE user_id = p_target_id::UUID;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'forum profile for user % not found', p_target_id;
            END IF;
        WHEN 'user_mute' THEN
            UPDATE forum.forum_user_profiles SET mute_all_notifications = TRUE
             WHERE user_id = p_target_id::UUID;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'forum profile for user % not found', p_target_id;
            END IF;
        WHEN 'report_resolve' THEN
            UPDATE forum.reports
               SET resolved_by = p_moderator_id,
                   resolved_at = NOW(),
                   resolution_note = p_reason
             WHERE id = p_target_id;
        WHEN 'report_dismiss' THEN
            UPDATE forum.reports
               SET resolved_by = p_moderator_id,
                   resolved_at = NOW(),
                   resolution_note = COALESCE(p_reason, 'dismissed')
             WHERE id = p_target_id;
        WHEN 'tag_merge' THEN
            IF p_metadata_json ? 'canonical_id' THEN
                v_canonical := (p_metadata_json->>'canonical_id')::INTEGER;
                IF v_canonical = p_target_id::INTEGER THEN
                    RAISE EXCEPTION 'tag_merge cannot point a tag at itself (id %)', v_canonical;
                END IF;
                IF NOT EXISTS (
                    SELECT 1 FROM forum.tags
                     WHERE id = v_canonical AND status = 'active'
                ) THEN
                    RAISE EXCEPTION 'canonical tag % not active', v_canonical;
                END IF;
                UPDATE forum.tags
                   SET status = 'merged',
                       alias_of = v_canonical,
                       canonical_id = v_canonical
                 WHERE id = p_target_id::INTEGER;
            END IF;
        WHEN 'tag_deprecate' THEN
            UPDATE forum.tags SET status = 'deprecated'
             WHERE id = p_target_id::INTEGER;
        ELSE
            NULL;
    END CASE;

    RETURN v_action_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    TO service_role;

CREATE OR REPLACE FUNCTION forum.service_staff_remove_comment(
    p_user_id    UUID,
    p_comment_id TEXT,
    p_reason     TEXT DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_action_id      TEXT;
    v_comment_thread TEXT;
    v_comment_status forum.comment_status;
BEGIN
    IF NOT forum.has_staff_permission(p_user_id, x'00001002'::int) THEN
        RAISE EXCEPTION 'staff permissions required';
    END IF;

    SELECT thread_id, status
      INTO v_comment_thread, v_comment_status
      FROM forum.comments
     WHERE id = p_comment_id
       AND status <> 'removed'
       FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'comment % not found or already removed', p_comment_id;
    END IF;

    UPDATE forum.comments
       SET status = 'removed'
     WHERE id = p_comment_id;

    -- A draft was never counted.
    IF v_comment_status <> 'draft' THEN
        UPDATE forum.threads
           SET comment_count = GREATEST(comment_count - 1, 0)
         WHERE id = v_comment_thread;
    END IF;

    INSERT INTO forum.moderation_actions (
        moderator_id, kind, target_kind, target_id, reason, metadata_json
    )
    VALUES (
        p_user_id,
        'comment_remove',
        'comment',
        p_comment_id,
        p_reason,
        jsonb_build_object('via', 'service_staff_remove_comment')
    )
    RETURNING id INTO v_action_id;

    RETURN v_action_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_staff_remove_comment(UUID, TEXT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_staff_remove_comment(UUID, TEXT, TEXT)
    TO service_role;

-- Put the counters back to what the vote rows say. Votes wait for the lock, so
-- none is cast between the count and the write.
LOCK TABLE forum.thread_votes, forum.comment_votes IN SHARE MODE;

WITH votes AS (
    SELECT v.voter_id, t.author_id, v.direction
      FROM forum.thread_votes v
      JOIN forum.threads t ON t.id = v.thread_id
    UNION ALL
    SELECT v.voter_id, c.author_id, v.direction
      FROM forum.comment_votes v
      JOIN forum.comments c ON c.id = v.comment_id
), sides AS (
    SELECT voter_id AS user_id, TRUE AS given, direction FROM votes
    UNION ALL
    SELECT author_id, FALSE, direction FROM votes WHERE author_id <> voter_id
), tally AS (
    SELECT user_id,
           count(*) FILTER (WHERE given AND direction = 'up')       AS up_given,
           count(*) FILTER (WHERE given AND direction = 'down')     AS down_given,
           count(*) FILTER (WHERE NOT given AND direction = 'up')   AS up_received,
           count(*) FILTER (WHERE NOT given AND direction = 'down') AS down_received
      FROM sides
     GROUP BY user_id
), want AS (
    SELECT q.user_id,
           COALESCE(y.up_given, 0)      AS up_given,
           COALESCE(y.down_given, 0)    AS down_given,
           COALESCE(y.up_received, 0)   AS up_received,
           COALESCE(y.down_received, 0) AS down_received
      FROM forum.forum_user_profiles q
      LEFT JOIN tally y ON y.user_id = q.user_id
)
UPDATE forum.forum_user_profiles p
   SET upvotes_given      = w.up_given,
       downvotes_given    = w.down_given,
       upvotes_received   = w.up_received,
       downvotes_received = w.down_received
  FROM want w
 WHERE w.user_id = p.user_id
   AND (p.upvotes_given, p.downvotes_given, p.upvotes_received, p.downvotes_received)
       IS DISTINCT FROM (w.up_given, w.down_given, w.up_received, w.down_received);

-- migrate:down

-- The recount stays: the inflated numbers were not kept.
CREATE OR REPLACE FUNCTION forum.service_cast_thread_vote(
    p_user_id   UUID,
    p_thread_id TEXT,
    p_direction forum.vote_direction
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_old           forum.vote_direction;
    v_delta_up      INTEGER := 0;
    v_delta_down    INTEGER := 0;
    v_thread_author UUID;
BEGIN
    IF forum.is_user_banned(p_user_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    -- Item 6: per-(thread, voter) advisory lock so concurrent vote flips
    -- serialize and counter deltas stay coherent.
    PERFORM pg_advisory_xact_lock(hashtextextended(
        'forum.thread_vote:' || p_thread_id || ':' || p_user_id::TEXT, 0));

    PERFORM 1
      FROM forum.threads
     WHERE id = p_thread_id
       AND status = 'active';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % not votable', p_thread_id;
    END IF;

    PERFORM forum.service_ensure_user_profile(p_user_id);

    SELECT direction
      INTO v_old
      FROM forum.thread_votes
     WHERE thread_id = p_thread_id AND voter_id = p_user_id
         FOR UPDATE;

    IF v_old = 'up'   THEN v_delta_up := v_delta_up - 1; END IF;
    IF v_old = 'down' THEN v_delta_down := v_delta_down - 1; END IF;
    IF p_direction = 'up'   THEN v_delta_up := v_delta_up + 1; END IF;
    IF p_direction = 'down' THEN v_delta_down := v_delta_down + 1; END IF;

    -- Item 6: clearing deletes the row instead of leaving a 'cleared' tombstone.
    IF p_direction = 'cleared' THEN
        DELETE FROM forum.thread_votes
         WHERE thread_id = p_thread_id AND voter_id = p_user_id;
    ELSE
        INSERT INTO forum.thread_votes (thread_id, voter_id, direction)
             VALUES (p_thread_id, p_user_id, p_direction)
        ON CONFLICT (thread_id, voter_id)
        DO UPDATE SET direction  = EXCLUDED.direction,
                      updated_at = NOW();
    END IF;

    UPDATE forum.threads
       SET upvote_count   = upvote_count + v_delta_up,
           downvote_count = downvote_count + v_delta_down,
           score          = score + v_delta_up - v_delta_down,
           last_activity_at = NOW()
     WHERE id = p_thread_id
     RETURNING author_id INTO v_thread_author;

    UPDATE forum.forum_user_profiles
       SET upvotes_given   = upvotes_given   + GREATEST(v_delta_up,   0),
           downvotes_given = downvotes_given + GREATEST(v_delta_down, 0),
           last_active_at  = NOW()
     WHERE user_id = p_user_id;

    IF v_thread_author IS NOT NULL AND v_thread_author <> p_user_id THEN
        UPDATE forum.forum_user_profiles
           SET upvotes_received   = upvotes_received   + GREATEST(v_delta_up,   0),
               downvotes_received = downvotes_received + GREATEST(v_delta_down, 0),
               karma              = karma + v_delta_up - v_delta_down
         WHERE user_id = v_thread_author;
    END IF;

    RETURN p_direction::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_cast_thread_vote(UUID, TEXT, forum.vote_direction)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_cast_thread_vote(UUID, TEXT, forum.vote_direction)
    TO service_role;

CREATE OR REPLACE FUNCTION forum.service_cast_comment_vote(
    p_user_id    UUID,
    p_comment_id TEXT,
    p_direction  forum.vote_direction
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_old            forum.vote_direction;
    v_delta_up       INTEGER := 0;
    v_delta_down     INTEGER := 0;
    v_comment_author UUID;
BEGIN
    IF forum.is_user_banned(p_user_id) THEN
        RAISE EXCEPTION 'forum user is banned';
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended(
        'forum.comment_vote:' || p_comment_id || ':' || p_user_id::TEXT, 0));

    PERFORM 1
      FROM forum.comments
     WHERE id = p_comment_id
       AND status = 'active';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'comment % not votable', p_comment_id;
    END IF;

    PERFORM forum.service_ensure_user_profile(p_user_id);

    SELECT direction
      INTO v_old
      FROM forum.comment_votes
     WHERE comment_id = p_comment_id AND voter_id = p_user_id
         FOR UPDATE;

    IF v_old = 'up'   THEN v_delta_up := v_delta_up - 1; END IF;
    IF v_old = 'down' THEN v_delta_down := v_delta_down - 1; END IF;
    IF p_direction = 'up'   THEN v_delta_up := v_delta_up + 1; END IF;
    IF p_direction = 'down' THEN v_delta_down := v_delta_down + 1; END IF;

    IF p_direction = 'cleared' THEN
        DELETE FROM forum.comment_votes
         WHERE comment_id = p_comment_id AND voter_id = p_user_id;
    ELSE
        INSERT INTO forum.comment_votes (comment_id, voter_id, direction)
             VALUES (p_comment_id, p_user_id, p_direction)
        ON CONFLICT (comment_id, voter_id)
        DO UPDATE SET direction  = EXCLUDED.direction,
                      updated_at = NOW();
    END IF;

    UPDATE forum.comments
       SET upvote_count   = upvote_count + v_delta_up,
           downvote_count = downvote_count + v_delta_down,
           score          = score + v_delta_up - v_delta_down
     WHERE id = p_comment_id
     RETURNING author_id INTO v_comment_author;

    UPDATE forum.forum_user_profiles
       SET upvotes_given   = upvotes_given   + GREATEST(v_delta_up,   0),
           downvotes_given = downvotes_given + GREATEST(v_delta_down, 0),
           last_active_at  = NOW()
     WHERE user_id = p_user_id;

    IF v_comment_author IS NOT NULL AND v_comment_author <> p_user_id THEN
        UPDATE forum.forum_user_profiles
           SET upvotes_received   = upvotes_received   + GREATEST(v_delta_up,   0),
               downvotes_received = downvotes_received + GREATEST(v_delta_down, 0),
               karma              = karma + v_delta_up - v_delta_down
         WHERE user_id = v_comment_author;
    END IF;

    RETURN p_direction::TEXT;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_cast_comment_vote(UUID, TEXT, forum.vote_direction)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_cast_comment_vote(UUID, TEXT, forum.vote_direction)
    TO service_role;

CREATE OR REPLACE FUNCTION forum.service_record_moderation(
    p_moderator_id   UUID,
    p_kind           forum.moderation_action_kind,
    p_target_kind    forum.target_kind,
    p_target_id      TEXT,
    p_reason         TEXT DEFAULT NULL,
    p_metadata_json  JSONB DEFAULT NULL,
    p_correlation_id TEXT DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_action_id    TEXT;
    v_canonical    INTEGER;
    v_old_space    UUID;
    v_old_status   forum.thread_status;
    v_thread_space UUID;
    v_comment_thread TEXT;
    v_kind_text    TEXT;
BEGIN
    IF NOT forum.has_staff_permission(p_moderator_id, x'00001002'::int) THEN
        RAISE EXCEPTION 'only staff can record a moderation action';
    END IF;

    -- Reject obvious mismatches (comment_remove against a thread, etc).
    -- Cheaper than discovering the same in a per-branch UPDATE that
    -- silently zero-rows.
    v_kind_text := p_kind::TEXT;
    IF v_kind_text LIKE 'thread_%'  AND p_target_kind <> 'thread'  THEN
        RAISE EXCEPTION 'kind % requires target_kind=thread (got %)',  p_kind, p_target_kind;
    END IF;
    IF v_kind_text LIKE 'comment_%' AND p_target_kind <> 'comment' THEN
        RAISE EXCEPTION 'kind % requires target_kind=comment (got %)', p_kind, p_target_kind;
    END IF;
    IF v_kind_text LIKE 'user_%'    AND p_target_kind <> 'user'    THEN
        RAISE EXCEPTION 'kind % requires target_kind=user (got %)',    p_kind, p_target_kind;
    END IF;

    INSERT INTO forum.moderation_actions (
        moderator_id, kind, target_kind, target_id, reason,
        metadata_json, correlation_id
    )
    VALUES (
        p_moderator_id, p_kind, p_target_kind, p_target_id, p_reason,
        p_metadata_json, p_correlation_id
    )
    RETURNING id INTO v_action_id;

    CASE p_kind
        WHEN 'thread_lock' THEN
            UPDATE forum.threads SET status = 'locked', locked = TRUE
             WHERE id = p_target_id AND status <> 'removed';
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not lockable', p_target_id;
            END IF;
        WHEN 'thread_unlock' THEN
            UPDATE forum.threads SET status = 'active', locked = FALSE
             WHERE id = p_target_id AND status = 'locked';
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not unlockable', p_target_id;
            END IF;
        WHEN 'thread_remove'  THEN
            -- Decrement space.thread_count only on the active→removed
            -- edge so repeated remove calls don't drift the counter.
            UPDATE forum.threads
               SET status = 'removed'
             WHERE id = p_target_id
               AND status <> 'removed'
            RETURNING space_id INTO v_thread_space;
            IF FOUND THEN
                UPDATE forum.spaces
                   SET thread_count = GREATEST(thread_count - 1, 0),
                       updated_at   = NOW()
                 WHERE id = v_thread_space;
            END IF;
        WHEN 'thread_restore' THEN
            UPDATE forum.threads
               SET status = 'active'
             WHERE id = p_target_id
               AND status = 'removed'
            RETURNING space_id INTO v_thread_space;
            IF FOUND THEN
                UPDATE forum.spaces
                   SET thread_count = thread_count + 1,
                       updated_at   = NOW()
                 WHERE id = v_thread_space;
            END IF;
        WHEN 'thread_pin' THEN
            UPDATE forum.threads SET pinned = TRUE  WHERE id = p_target_id;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not found for pin', p_target_id;
            END IF;
        WHEN 'thread_unpin' THEN
            UPDATE forum.threads SET pinned = FALSE WHERE id = p_target_id;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'thread % not found for unpin', p_target_id;
            END IF;
        WHEN 'thread_move'    THEN
            IF p_metadata_json ? 'space_id' THEN
                UPDATE forum.threads
                   SET space_id = (p_metadata_json->>'space_id')::UUID
                 WHERE id = p_target_id
                RETURNING space_id INTO v_thread_space;
                -- Bump destination + decrement source to keep
                -- per-space thread_count accurate.
                IF FOUND AND p_metadata_json ? 'from_space_id' THEN
                    v_old_space := (p_metadata_json->>'from_space_id')::UUID;
                    UPDATE forum.spaces SET thread_count = GREATEST(thread_count - 1, 0)
                     WHERE id = v_old_space;
                    UPDATE forum.spaces SET thread_count = thread_count + 1
                     WHERE id = v_thread_space;
                END IF;
            END IF;
        WHEN 'comment_remove'  THEN
            UPDATE forum.comments
               SET status = 'removed'
             WHERE id = p_target_id
               AND status <> 'removed'
            RETURNING thread_id INTO v_comment_thread;
            IF FOUND THEN
                UPDATE forum.threads
                   SET comment_count = GREATEST(comment_count - 1, 0)
                 WHERE id = v_comment_thread;
            END IF;
        WHEN 'comment_restore' THEN
            UPDATE forum.comments
               SET status = 'active'
             WHERE id = p_target_id
               AND status = 'removed'
            RETURNING thread_id INTO v_comment_thread;
            IF FOUND THEN
                UPDATE forum.threads
                   SET comment_count = comment_count + 1
                 WHERE id = v_comment_thread;
            END IF;
        WHEN 'user_ban' THEN
            UPDATE forum.forum_user_profiles
               SET is_banned = TRUE,
                   ban_reason = COALESCE(p_reason, ban_reason),
                   ban_expires_at = NULLIF(p_metadata_json->>'expires_at','')::TIMESTAMPTZ
             WHERE user_id = p_target_id::UUID;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'forum profile for user % not found', p_target_id;
            END IF;
        WHEN 'user_unban' THEN
            UPDATE forum.forum_user_profiles
               SET is_banned = FALSE, ban_reason = NULL, ban_expires_at = NULL
             WHERE user_id = p_target_id::UUID;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'forum profile for user % not found', p_target_id;
            END IF;
        WHEN 'user_mute' THEN
            UPDATE forum.forum_user_profiles SET mute_all_notifications = TRUE
             WHERE user_id = p_target_id::UUID;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'forum profile for user % not found', p_target_id;
            END IF;
        WHEN 'report_resolve' THEN
            UPDATE forum.reports
               SET resolved_by = p_moderator_id,
                   resolved_at = NOW(),
                   resolution_note = p_reason
             WHERE id = p_target_id;
        WHEN 'report_dismiss' THEN
            UPDATE forum.reports
               SET resolved_by = p_moderator_id,
                   resolved_at = NOW(),
                   resolution_note = COALESCE(p_reason, 'dismissed')
             WHERE id = p_target_id;
        WHEN 'tag_merge' THEN
            IF p_metadata_json ? 'canonical_id' THEN
                v_canonical := (p_metadata_json->>'canonical_id')::INTEGER;
                IF v_canonical = p_target_id::INTEGER THEN
                    RAISE EXCEPTION 'tag_merge cannot point a tag at itself (id %)', v_canonical;
                END IF;
                IF NOT EXISTS (
                    SELECT 1 FROM forum.tags
                     WHERE id = v_canonical AND status = 'active'
                ) THEN
                    RAISE EXCEPTION 'canonical tag % not active', v_canonical;
                END IF;
                UPDATE forum.tags
                   SET status = 'merged',
                       alias_of = v_canonical,
                       canonical_id = v_canonical
                 WHERE id = p_target_id::INTEGER;
            END IF;
        WHEN 'tag_deprecate' THEN
            UPDATE forum.tags SET status = 'deprecated'
             WHERE id = p_target_id::INTEGER;
        ELSE
            NULL;
    END CASE;

    RETURN v_action_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    TO service_role;

CREATE OR REPLACE FUNCTION forum.service_staff_remove_comment(
    p_user_id    UUID,
    p_comment_id TEXT,
    p_reason     TEXT DEFAULT NULL
)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
DECLARE
    v_action_id      TEXT;
    v_comment_thread TEXT;
BEGIN
    IF NOT forum.has_staff_permission(p_user_id, x'00001002'::int) THEN
        RAISE EXCEPTION 'staff permissions required';
    END IF;

    UPDATE forum.comments
       SET status = 'removed'
     WHERE id = p_comment_id
       AND status <> 'removed'
    RETURNING thread_id INTO v_comment_thread;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'comment % not found or already removed', p_comment_id;
    END IF;

    UPDATE forum.threads
       SET comment_count = GREATEST(comment_count - 1, 0)
     WHERE id = v_comment_thread;

    INSERT INTO forum.moderation_actions (
        moderator_id, kind, target_kind, target_id, reason, metadata_json
    )
    VALUES (
        p_user_id,
        'comment_remove',
        'comment',
        p_comment_id,
        p_reason,
        jsonb_build_object('via', 'service_staff_remove_comment')
    )
    RETURNING id INTO v_action_id;

    RETURN v_action_id;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_staff_remove_comment(UUID, TEXT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_staff_remove_comment(UUID, TEXT, TEXT)
    TO service_role;
