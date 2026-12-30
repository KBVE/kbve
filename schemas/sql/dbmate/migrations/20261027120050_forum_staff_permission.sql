-- migrate:up

-- ============================================================
-- FORUM — staff gates read the staff.members bitmask. forum.is_staff
-- passes any non-zero grant, so a DASHBOARD_VIEW-only member could
-- moderate. Moderation now asks for MODERATOR or CONTENT_MODERATE
-- (0x1002); forum.is_staff stays for "show the staff tools".
--
-- Source of truth: schemas/sql/schema/forum/forum_core.sql,
--                  schemas/sql/schema/forum/forum_rpcs.sql
-- Depends on: 20260429210000
-- ============================================================

-- The forum's reading of staff.members' bitmask, the test
-- staff._check_actor_permission makes: any of p_flags, or superadmin.
-- A boolean rather than a raise, and NULL is nobody rather than
-- service_role, because every forum caller names its actor.
CREATE OR REPLACE FUNCTION forum.has_staff_permission(p_user_id UUID, p_flags INTEGER)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
STABLE
AS $$
BEGIN
    IF p_user_id IS NULL THEN
        RETURN FALSE;
    END IF;
    RETURN EXISTS (
        SELECT 1 FROM staff.members
         WHERE user_id = p_user_id
           AND (permissions & (p_flags | x'40000000'::int)) <> 0
    );
END;
$$;

REVOKE ALL ON FUNCTION forum.has_staff_permission(UUID, INTEGER) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.has_staff_permission(UUID, INTEGER) TO service_role;

CREATE OR REPLACE FUNCTION forum.service_staff_edit_comment(
    p_user_id    UUID,
    p_comment_id TEXT,
    p_new_body   TEXT,
    p_reason     TEXT DEFAULT NULL
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
BEGIN
    IF NOT forum.has_staff_permission(p_user_id, x'00001002'::int) THEN
        RAISE EXCEPTION 'staff permissions required';
    END IF;

    IF p_new_body IS NULL OR length(p_new_body) < 1 OR length(p_new_body) > 20000 THEN
        RAISE EXCEPTION 'invalid comment body length';
    END IF;

    UPDATE forum.comments
       SET body           = p_new_body,
           edited_at      = NOW(),
           revision_count = revision_count + 1
     WHERE id = p_comment_id
       AND status IN ('active', 'flagged');
    IF NOT FOUND THEN
        RAISE EXCEPTION 'comment % not found or not editable', p_comment_id;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_staff_edit_comment(UUID, TEXT, TEXT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_staff_edit_comment(UUID, TEXT, TEXT, TEXT)
    TO service_role;

-- Mirrors the comment_remove branch in service_record_moderation but
-- enforces the staff gate inline. Decrements the parent thread's
-- comment_count and writes to forum.moderation_actions for the audit
-- trail.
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

NOTIFY pgrst, 'reload schema';

-- migrate:down

CREATE OR REPLACE FUNCTION forum.service_staff_edit_comment(
    p_user_id    UUID,
    p_comment_id TEXT,
    p_new_body   TEXT,
    p_reason     TEXT DEFAULT NULL
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '1s'
AS $$
BEGIN
    IF NOT forum.is_staff(p_user_id) THEN
        RAISE EXCEPTION 'staff permissions required';
    END IF;

    IF p_new_body IS NULL OR length(p_new_body) < 1 OR length(p_new_body) > 20000 THEN
        RAISE EXCEPTION 'invalid comment body length';
    END IF;

    UPDATE forum.comments
       SET body           = p_new_body,
           edited_at      = NOW(),
           revision_count = revision_count + 1
     WHERE id = p_comment_id
       AND status IN ('active', 'flagged');
    IF NOT FOUND THEN
        RAISE EXCEPTION 'comment % not found or not editable', p_comment_id;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_staff_edit_comment(UUID, TEXT, TEXT, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_staff_edit_comment(UUID, TEXT, TEXT, TEXT)
    TO service_role;

-- Mirrors the comment_remove branch in service_record_moderation but
-- enforces the staff gate inline. Decrements the parent thread's
-- comment_count and writes to forum.moderation_actions for the audit
-- trail.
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
    IF NOT forum.is_staff(p_user_id) THEN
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

DROP FUNCTION IF EXISTS forum.has_staff_permission(UUID, INTEGER);

NOTIFY pgrst, 'reload schema';
