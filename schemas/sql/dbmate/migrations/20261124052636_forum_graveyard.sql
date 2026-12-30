-- migrate:up

-- ============================================================
-- FORUM — a deleted space or thread goes to the graveyard.
--
-- threads.space_id cascaded, so one DELETE of a space took every
-- thread and comment in it. A delete now hides the space under
-- `graveyard`, or the thread where it is, and keeps everything;
-- service_restore_space and service_restore_thread undo it.
-- RESTRICT holds if the trigger is ever off.
--
-- Source of truth: schemas/sql/schema/forum/forum_graveyard.sql
-- Depends on: 20261027120100_forum_thread_listings
-- ============================================================

-- The swap locks threads and spaces; give up rather than queue readers behind
-- a long transaction. Safe to run again.
SET LOCAL lock_timeout = '3s';

ALTER TABLE forum.threads
    DROP CONSTRAINT threads_space_id_fkey,
    ADD CONSTRAINT threads_space_id_fkey
        FOREIGN KEY (space_id) REFERENCES forum.spaces(id) ON DELETE RESTRICT;

INSERT INTO forum.spaces (slug, name, description, status, post_policy, sort_order) VALUES
    ('graveyard', 'Graveyard', 'Deleted spaces and their threads, kept so they can be restored.', 'suspended', 'staff', 10000)
ON CONFLICT (slug) DO NOTHING;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM forum.spaces WHERE slug = 'graveyard' AND status = 'suspended' AND post_policy = 'staff') THEN
        RAISE EXCEPTION 'a space called graveyard already exists and is not the hidden one';
    END IF;
END;
$$;

CREATE TABLE IF NOT EXISTS forum.graveyard_spaces (
    space_id        UUID PRIMARY KEY REFERENCES forum.spaces(id) ON DELETE RESTRICT,
    status          forum.space_status NOT NULL,
    parent_space_id UUID,
    buried_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    buried_by       TEXT NOT NULL DEFAULT session_user
);

CREATE TABLE IF NOT EXISTS forum.graveyard_threads (
    thread_id TEXT PRIMARY KEY REFERENCES forum.threads(id) ON DELETE CASCADE,
    -- The burial it belongs to; null for a thread deleted on its own.
    space_id  UUID REFERENCES forum.graveyard_spaces(space_id) ON DELETE CASCADE,
    status    forum.thread_status NOT NULL,
    buried_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    buried_by TEXT NOT NULL DEFAULT session_user
);

CREATE INDEX IF NOT EXISTS idx_graveyard_threads_space ON forum.graveyard_threads (space_id);

ALTER TABLE forum.graveyard_spaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE forum.graveyard_threads ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON forum.graveyard_spaces, forum.graveyard_threads FROM PUBLIC, anon, authenticated;
-- Only the functions below write a burial record.
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON forum.graveyard_spaces, forum.graveyard_threads FROM service_role;

-- Returning NULL cancels the delete. A policy on threads does not look at the
-- space, so the threads are hidden by their own status.
CREATE OR REPLACE FUNCTION forum.bury_space()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_graveyard UUID;
    v_ids       TEXT[];
    v_statuses  forum.thread_status[];
BEGIN
    IF OLD.slug = 'graveyard' THEN
        RAISE EXCEPTION 'the graveyard cannot be deleted';
    END IF;
    IF EXISTS (SELECT 1 FROM forum.graveyard_spaces WHERE space_id = OLD.id) THEN
        RAISE EXCEPTION 'space % is already in the graveyard', OLD.slug;
    END IF;
    IF EXISTS (SELECT 1 FROM forum.spaces WHERE parent_space_id = OLD.id) THEN
        RAISE EXCEPTION 'space % has spaces under it; move or delete those first', OLD.slug;
    END IF;
    SELECT id INTO v_graveyard FROM forum.spaces WHERE slug = 'graveyard';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'there is no graveyard to move space % to', OLD.slug;
    END IF;

    SELECT array_agg(t.id), array_agg(t.status) INTO v_ids, v_statuses
      FROM (SELECT id, status FROM forum.threads h
             WHERE space_id = OLD.id
               AND NOT EXISTS (SELECT 1 FROM forum.graveyard_threads g WHERE g.thread_id = h.id)
             ORDER BY id FOR UPDATE) t;

    UPDATE forum.threads SET status = 'removed'
     WHERE id = ANY(v_ids) AND status <> 'removed';

    UPDATE forum.spaces SET status = 'suspended', parent_space_id = v_graveyard
     WHERE id = OLD.id;

    INSERT INTO forum.graveyard_spaces (space_id, status, parent_space_id)
    VALUES (OLD.id, OLD.status, OLD.parent_space_id);

    INSERT INTO forum.graveyard_threads (thread_id, space_id, status)
    SELECT t.id, OLD.id, t.status FROM unnest(v_ids, v_statuses) AS t(id, status);

    RAISE NOTICE 'space % was moved to the graveyard, not deleted', OLD.slug;
    RETURN NULL;
END;
$$;

REVOKE ALL ON FUNCTION forum.bury_space() FROM PUBLIC;

CREATE OR REPLACE TRIGGER spaces_bury
    BEFORE DELETE ON forum.spaces
    FOR EACH ROW EXECUTE FUNCTION forum.bury_space();

-- A thread whose author's account is being deleted goes with it. Only a cascade
-- can do that, and an auth.users this cannot read proves nothing.
CREATE OR REPLACE FUNCTION forum.bury_thread()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF pg_trigger_depth() > 1
       AND NOT EXISTS (SELECT 1 FROM auth.users WHERE id = OLD.author_id) THEN
        IF NOT EXISTS (SELECT 1 FROM auth.users) THEN
            RAISE EXCEPTION 'auth.users is empty or cannot be read; thread % was not deleted', OLD.id;
        END IF;
        RETURN OLD;
    END IF;
    IF EXISTS (SELECT 1 FROM forum.graveyard_threads WHERE thread_id = OLD.id) THEN
        RAISE NOTICE 'thread % is already in the graveyard', OLD.id;
        RETURN NULL;
    END IF;

    UPDATE forum.threads SET status = 'removed' WHERE id = OLD.id;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % could not be hidden and was not deleted', OLD.id;
    END IF;

    INSERT INTO forum.graveyard_threads (thread_id, space_id, status)
    VALUES (OLD.id, NULL, OLD.status);

    -- Taken first, so the count sees a post that was committing.
    PERFORM 1 FROM forum.spaces WHERE id = OLD.space_id FOR UPDATE;
    UPDATE forum.spaces s
       SET thread_count = (SELECT count(*) FROM forum.threads t WHERE t.space_id = s.id AND t.status <> 'removed')
     WHERE s.id = OLD.space_id;

    RAISE NOTICE 'thread % was moved to the graveyard, not deleted', OLD.id;
    RETURN NULL;
END;
$$;

REVOKE ALL ON FUNCTION forum.bury_thread() FROM PUBLIC;

CREATE OR REPLACE TRIGGER threads_bury
    BEFORE DELETE ON forum.threads
    FOR EACH ROW EXECUTE FUNCTION forum.bury_thread();

-- A moderation act on a buried thread would show it early, or be undone by
-- the restore.
CREATE OR REPLACE FUNCTION forum.thread_graveyard_guard()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'UPDATE'
       AND (NEW.status, NEW.space_id) IS DISTINCT FROM (OLD.status, OLD.space_id)
       AND EXISTS (SELECT 1 FROM forum.graveyard_threads WHERE thread_id = OLD.id) THEN
        RAISE EXCEPTION 'thread % is in the graveyard; restore it first', OLD.id;
    END IF;
    IF TG_OP = 'INSERT' OR NEW.space_id <> OLD.space_id THEN
        -- Waits for a burial in flight, so its record is seen below.
        PERFORM 1 FROM forum.spaces WHERE id = NEW.space_id FOR KEY SHARE;
        IF EXISTS (SELECT 1 FROM forum.graveyard_spaces WHERE space_id = NEW.space_id) THEN
            RAISE EXCEPTION 'space % is in the graveyard', NEW.space_id;
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION forum.thread_graveyard_guard() FROM PUBLIC;

CREATE OR REPLACE TRIGGER threads_graveyard_guard
    BEFORE INSERT OR UPDATE OF status, space_id ON forum.threads
    FOR EACH ROW EXECUTE FUNCTION forum.thread_graveyard_guard();

CREATE OR REPLACE FUNCTION forum.refuse_truncate()
RETURNS TRIGGER
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    RAISE EXCEPTION '% cannot be truncated', TG_TABLE_NAME;
END;
$$;

REVOKE ALL ON FUNCTION forum.refuse_truncate() FROM PUBLIC;

CREATE OR REPLACE TRIGGER spaces_refuse_truncate
    BEFORE TRUNCATE ON forum.spaces
    FOR EACH STATEMENT EXECUTE FUNCTION forum.refuse_truncate();

CREATE OR REPLACE TRIGGER threads_refuse_truncate
    BEFORE TRUNCATE ON forum.threads
    FOR EACH STATEMENT EXECUTE FUNCTION forum.refuse_truncate();

CREATE OR REPLACE FUNCTION forum.space_graveyard_guard()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    IF (NEW.slug, NEW.status, NEW.parent_space_id) IS NOT DISTINCT FROM (OLD.slug, OLD.status, OLD.parent_space_id) THEN
        RETURN NEW;
    END IF;
    IF OLD.slug = 'graveyard' THEN
        RAISE EXCEPTION 'the graveyard cannot be changed';
    END IF;
    IF EXISTS (SELECT 1 FROM forum.graveyard_spaces WHERE space_id = OLD.id) THEN
        RAISE EXCEPTION 'space % is in the graveyard; restore it first', OLD.slug;
    END IF;
    IF NEW.parent_space_id IS DISTINCT FROM OLD.parent_space_id
       AND EXISTS (SELECT 1 FROM forum.graveyard_spaces WHERE space_id = NEW.parent_space_id) THEN
        RAISE EXCEPTION 'space % is in the graveyard', NEW.parent_space_id;
    END IF;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION forum.space_graveyard_guard() FROM PUBLIC;

CREATE OR REPLACE TRIGGER spaces_graveyard_guard
    BEFORE UPDATE OF slug, status, parent_space_id ON forum.spaces
    FOR EACH ROW EXECUTE FUNCTION forum.space_graveyard_guard();

-- A removal of a buried thread changes no row, so it is kept with the burial.
-- The lock waits for a burial in flight.
CREATE OR REPLACE FUNCTION forum.moderation_marks_buried()
RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
    PERFORM 1 FROM forum.threads WHERE id = NEW.target_id FOR UPDATE;
    UPDATE forum.graveyard_threads SET status = 'removed' WHERE thread_id = NEW.target_id;
    RETURN NULL;
END;
$$;

REVOKE ALL ON FUNCTION forum.moderation_marks_buried() FROM PUBLIC;

CREATE OR REPLACE TRIGGER moderation_marks_buried
    AFTER INSERT ON forum.moderation_actions
    FOR EACH ROW WHEN (NEW.kind = 'thread_remove')
    EXECUTE FUNCTION forum.moderation_marks_buried();

-- Puts a space back as it was and returns how many threads show again. A
-- thread a moderator removed since it was buried stays removed.
CREATE OR REPLACE FUNCTION forum.service_restore_space(p_space_id UUID)
RETURNS INTEGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_grave    forum.graveyard_spaces;
    v_ids      TEXT[];
    v_statuses forum.thread_status[];
    v_threads  INTEGER;
BEGIN
    SELECT * INTO v_grave FROM forum.graveyard_spaces WHERE space_id = p_space_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'space % is not in the graveyard', p_space_id;
    END IF;
    IF EXISTS (SELECT 1 FROM forum.graveyard_spaces WHERE space_id = v_grave.parent_space_id) THEN
        RAISE EXCEPTION 'restore the space above % first', p_space_id;
    END IF;

    SELECT array_agg(g.thread_id), array_agg(g.status) INTO v_ids, v_statuses
      FROM forum.graveyard_threads g
     WHERE g.space_id = p_space_id
       AND g.status <> 'removed';

    DELETE FROM forum.graveyard_threads WHERE space_id = p_space_id;
    DELETE FROM forum.graveyard_spaces WHERE space_id = p_space_id;

    UPDATE forum.spaces
       SET status = v_grave.status,
           parent_space_id = (SELECT id FROM forum.spaces WHERE id = v_grave.parent_space_id)
     WHERE id = p_space_id;

    UPDATE forum.threads t SET status = r.status
      FROM unnest(v_ids, v_statuses) AS r(id, status)
     WHERE t.id = r.id;
    GET DIAGNOSTICS v_threads = ROW_COUNT;

    UPDATE forum.spaces s
       SET thread_count = (SELECT count(*) FROM forum.threads t WHERE t.space_id = s.id AND t.status <> 'removed')
     WHERE s.id = p_space_id;
    RETURN v_threads;
END;
$$;

REVOKE ALL ON FUNCTION forum.service_restore_space(UUID) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_restore_space(UUID) TO service_role;

-- Puts back a thread deleted on its own; false when a moderator removed it
-- since, which stands.
CREATE OR REPLACE FUNCTION forum.service_restore_thread(p_thread_id TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_grave forum.graveyard_threads;
    v_space UUID;
BEGIN
    SELECT * INTO v_grave FROM forum.graveyard_threads WHERE thread_id = p_thread_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'thread % is not in the graveyard', p_thread_id;
    END IF;
    IF v_grave.space_id IS NOT NULL THEN
        RAISE EXCEPTION 'thread % was buried with its space; restore the space', p_thread_id;
    END IF;
    SELECT space_id INTO v_space FROM forum.threads WHERE id = p_thread_id;
    IF EXISTS (SELECT 1 FROM forum.graveyard_spaces WHERE space_id = v_space) THEN
        RAISE EXCEPTION 'restore the space of thread % first', p_thread_id;
    END IF;

    DELETE FROM forum.graveyard_threads WHERE thread_id = p_thread_id;
    UPDATE forum.threads SET status = v_grave.status WHERE id = p_thread_id;
    PERFORM 1 FROM forum.spaces WHERE id = v_space FOR UPDATE;
    UPDATE forum.spaces s
       SET thread_count = (SELECT count(*) FROM forum.threads t WHERE t.space_id = s.id AND t.status <> 'removed')
     WHERE s.id = v_space;
    RETURN v_grave.status <> 'removed';
END;
$$;

REVOKE ALL ON FUNCTION forum.service_restore_thread(TEXT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.service_restore_thread(TEXT) TO service_role;

-- A comment shows only where its thread does.
DROP POLICY IF EXISTS comments_select ON forum.comments;
CREATE POLICY comments_select ON forum.comments
    FOR SELECT TO anon, authenticated
    USING (
        (
            status = 'active'
            AND EXISTS (SELECT 1 FROM forum.threads t WHERE t.id = thread_id)
        )
        OR (
            author_id = (SELECT auth.uid())
            AND status = 'draft'
        )
    );

-- migrate:down

-- The protection stays: undoing it is how threads would be lost.
SELECT 1;
