-- migrate:up

-- Round 3 of docs/plans/sql-migration-audit, the small ones.
--
-- service_record_moderation trusted whatever moderator id its caller passed;
-- it now asks for the same staff permission as the other staff RPCs. Nothing
-- in apps/ or services/ calls it yet.
--
-- A link request held a Minecraft UUID for good: the unique mc_uuid row of an
-- account that never verified blocked every other account. An unverified,
-- unsanctioned request whose code has expired now gives way. Suspended or
-- banned rows (bits 2 and 4) are kept, so the ban stays on record.
--
-- find_user_id_by_email matched an address nobody had proven they own, so an
-- account registered with someone else's email could be linked to as theirs.
--
-- link_host_ok read the host up to the first '/', but a browser reads '\' as
-- '/' and '@' as the end of userinfo, so https://evil.com\.github.com passed
-- as github. Pinned kinds refuse either character in the authority.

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


CREATE OR REPLACE FUNCTION mc.service_request_link(
    p_user_id UUID,
    p_mc_uuid TEXT
)
RETURNS INTEGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_mc_uuid TEXT;
    v_code INTEGER;
    v_existing_status INTEGER;
    v_now TIMESTAMPTZ := statement_timestamp();
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null'
            USING ERRCODE = '22004';
    END IF;

    v_mc_uuid := mc.normalize_mc_uuid(p_mc_uuid);

    -- Serialize by both Minecraft UUID and app user.
    -- This prevents same-user concurrent request races and same-MC-UUID races.
    PERFORM pg_advisory_xact_lock(hashtextextended(v_mc_uuid, 0));
    PERFORM pg_advisory_xact_lock(hashtextextended(p_user_id::TEXT, 1));

    SELECT status
    INTO v_existing_status
    FROM mc.auth
    WHERE user_id = p_user_id
    FOR UPDATE;

    IF v_existing_status IS NOT NULL AND (v_existing_status & 1) = 1 THEN
        RAISE EXCEPTION 'Account already has a verified Minecraft link. Unlink first.'
            USING ERRCODE = '23505';
    END IF;

    -- Refuse link requests from suspended/banned rows.
    -- Assumes bits 2 and 4 are SUSPENDED/BANNED, matching verify guard: (status & 6) = 0.
    IF v_existing_status IS NOT NULL AND (v_existing_status & 6) <> 0 THEN
        RAISE EXCEPTION 'Account is not allowed to request a Minecraft link.'
            USING ERRCODE = '42501';
    END IF;

    DELETE FROM mc.auth
    WHERE mc_uuid = v_mc_uuid
      AND user_id <> p_user_id
      AND (status & 7) = 0
      AND code_expires_at < v_now;

    IF EXISTS (
        SELECT 1
        FROM mc.auth
        WHERE mc_uuid = v_mc_uuid
          AND user_id <> p_user_id
    ) THEN
        RAISE EXCEPTION 'Minecraft UUID already linked to another account'
            USING ERRCODE = '23505';
    END IF;

    -- Cryptographically stronger 6-digit code than random().
    -- Generates 100000..999999.
    v_code := (
        100000
        + (
            (
                'x' || substr(
                    encode(extensions.gen_random_bytes(4), 'hex'),
                    1,
                    8
                )
            )::bit(32)::BIGINT % 900000
        )
    )::INTEGER;

    INSERT INTO mc.auth (
        user_id,
        mc_uuid,
        status,
        verification_code_hash,
        code_expires_at,
        verify_attempts,
        locked_until
    )
    VALUES (
        p_user_id,
        v_mc_uuid,
        0,
        extensions.crypt(v_code::TEXT, extensions.gen_salt('bf')),
        v_now + INTERVAL '10 minutes',
        0,
        NULL
    )
    ON CONFLICT (user_id) DO UPDATE
    SET
        mc_uuid = EXCLUDED.mc_uuid,
        status = 0,
        verification_code_hash = EXCLUDED.verification_code_hash,
        code_expires_at = EXCLUDED.code_expires_at,
        verify_attempts = 0,
        locked_until = NULL;

    RETURN v_code;
END;
$$;


CREATE OR REPLACE FUNCTION tracker.find_user_id_by_email(p_email TEXT)
RETURNS UUID
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT u.id
    FROM auth.users u
    WHERE u.email = lower(p_email)
      AND u.email_confirmed_at IS NOT NULL
    ORDER BY u.created_at DESC NULLS LAST, u.id DESC
    LIMIT 1;
$$;


create or replace function jobboard.link_host_ok(p_kind text, p_url text)
returns boolean
language sql
immutable
strict
set search_path = ''
as $$
    with h as (
        select lower(
            split_part(substring(p_url from '^https?://([^/?#]+)'), ':', 1)
        ) as host
    )
    select case
        when p_kind in ('github', 'linkedin', 'itch', 'artstation', 'x')
             and host ~ '[\\@]' then false
        else case p_kind
        when 'github' then host = 'github.com' or host like '%.github.com'
        when 'linkedin' then host = 'linkedin.com' or host like '%.linkedin.com'
        when 'itch' then host = 'itch.io' or host like '%.itch.io'
        when 'artstation'
            then host = 'artstation.com' or host like '%.artstation.com'
        when 'x'
            then host in ('x.com', 'twitter.com')
                or host like '%.x.com' or host like '%.twitter.com'
        else true
        end
    end
    from h;
$$;

REVOKE ALL ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    TO service_role;

ALTER FUNCTION mc.service_request_link(UUID, TEXT) OWNER TO service_role;
REVOKE ALL ON FUNCTION mc.service_request_link(UUID, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mc.service_request_link(UUID, TEXT) TO service_role;

ALTER FUNCTION tracker.find_user_id_by_email(TEXT) OWNER TO postgres;
REVOKE ALL ON FUNCTION tracker.find_user_id_by_email(TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION tracker.find_user_id_by_email(TEXT) TO service_role;

revoke all on function jobboard.link_host_ok(text, text) from public;
alter function jobboard.link_host_ok(text, text) owner to postgres;

NOTIFY pgrst, 'reload schema';

-- migrate:down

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


CREATE OR REPLACE FUNCTION mc.service_request_link(
    p_user_id UUID,
    p_mc_uuid TEXT
)
RETURNS INTEGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_mc_uuid TEXT;
    v_code INTEGER;
    v_existing_status INTEGER;
    v_now TIMESTAMPTZ := statement_timestamp();
BEGIN
    IF p_user_id IS NULL THEN
        RAISE EXCEPTION 'user_id cannot be null'
            USING ERRCODE = '22004';
    END IF;

    v_mc_uuid := mc.normalize_mc_uuid(p_mc_uuid);

    -- Serialize by both Minecraft UUID and app user.
    -- This prevents same-user concurrent request races and same-MC-UUID races.
    PERFORM pg_advisory_xact_lock(hashtextextended(v_mc_uuid, 0));
    PERFORM pg_advisory_xact_lock(hashtextextended(p_user_id::TEXT, 1));

    SELECT status
    INTO v_existing_status
    FROM mc.auth
    WHERE user_id = p_user_id
    FOR UPDATE;

    IF v_existing_status IS NOT NULL AND (v_existing_status & 1) = 1 THEN
        RAISE EXCEPTION 'Account already has a verified Minecraft link. Unlink first.'
            USING ERRCODE = '23505';
    END IF;

    -- Refuse link requests from suspended/banned rows.
    -- Assumes bits 2 and 4 are SUSPENDED/BANNED, matching verify guard: (status & 6) = 0.
    IF v_existing_status IS NOT NULL AND (v_existing_status & 6) <> 0 THEN
        RAISE EXCEPTION 'Account is not allowed to request a Minecraft link.'
            USING ERRCODE = '42501';
    END IF;

    IF EXISTS (
        SELECT 1
        FROM mc.auth
        WHERE mc_uuid = v_mc_uuid
          AND user_id <> p_user_id
    ) THEN
        RAISE EXCEPTION 'Minecraft UUID already linked to another account'
            USING ERRCODE = '23505';
    END IF;

    -- Cryptographically stronger 6-digit code than random().
    -- Generates 100000..999999.
    v_code := (
        100000
        + (
            (
                'x' || substr(
                    encode(extensions.gen_random_bytes(4), 'hex'),
                    1,
                    8
                )
            )::bit(32)::BIGINT % 900000
        )
    )::INTEGER;

    INSERT INTO mc.auth (
        user_id,
        mc_uuid,
        status,
        verification_code_hash,
        code_expires_at,
        verify_attempts,
        locked_until
    )
    VALUES (
        p_user_id,
        v_mc_uuid,
        0,
        extensions.crypt(v_code::TEXT, extensions.gen_salt('bf')),
        v_now + INTERVAL '10 minutes',
        0,
        NULL
    )
    ON CONFLICT (user_id) DO UPDATE
    SET
        mc_uuid = EXCLUDED.mc_uuid,
        status = 0,
        verification_code_hash = EXCLUDED.verification_code_hash,
        code_expires_at = EXCLUDED.code_expires_at,
        verify_attempts = 0,
        locked_until = NULL;

    RETURN v_code;
END;
$$;


CREATE OR REPLACE FUNCTION tracker.find_user_id_by_email(p_email TEXT)
RETURNS UUID
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT u.id
    FROM auth.users u
    WHERE u.email = lower(p_email)
    ORDER BY u.created_at DESC NULLS LAST, u.id DESC
    LIMIT 1;
$$;


create or replace function jobboard.link_host_ok(p_kind text, p_url text)
returns boolean
language sql
immutable
strict
set search_path = ''
as $$
    with h as (
        select lower(
            split_part(substring(p_url from '^https?://([^/?#]+)'), ':', 1)
        ) as host
    )
    select case p_kind
        when 'github' then host = 'github.com' or host like '%.github.com'
        when 'linkedin' then host = 'linkedin.com' or host like '%.linkedin.com'
        when 'itch' then host = 'itch.io' or host like '%.itch.io'
        when 'artstation'
            then host = 'artstation.com' or host like '%.artstation.com'
        when 'x'
            then host in ('x.com', 'twitter.com')
                or host like '%.x.com' or host like '%.twitter.com'
        else true
    end
    from h;
$$;

REVOKE ALL ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_record_moderation(UUID, forum.moderation_action_kind, forum.target_kind, TEXT, TEXT, JSONB, TEXT)
    TO service_role;

ALTER FUNCTION mc.service_request_link(UUID, TEXT) OWNER TO service_role;
REVOKE ALL ON FUNCTION mc.service_request_link(UUID, TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mc.service_request_link(UUID, TEXT) TO service_role;

ALTER FUNCTION tracker.find_user_id_by_email(TEXT) OWNER TO postgres;
REVOKE ALL ON FUNCTION tracker.find_user_id_by_email(TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION tracker.find_user_id_by_email(TEXT) TO service_role;

revoke all on function jobboard.link_host_ok(text, text) from public;
alter function jobboard.link_host_ok(text, text) owner to postgres;

NOTIFY pgrst, 'reload schema';
