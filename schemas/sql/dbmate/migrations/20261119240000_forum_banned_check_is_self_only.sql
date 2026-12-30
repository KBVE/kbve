-- migrate:up

-- forum.is_user_banned(uuid) was executable by authenticated, so any
-- signed-in user could ask whether any other user is banned (one of the
-- advisor's authenticated_security_definer_function_executable warnings).
-- Its only non-definer callers were the two insert policies, and they only
-- ever ask about the caller. They now use a no-argument check of the caller,
-- and the by-id function is left to the SECURITY DEFINER service RPCs, which
-- call it as their owner.

CREATE OR REPLACE FUNCTION forum.is_caller_banned()
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT forum.is_user_banned((SELECT auth.uid()));
$$;

REVOKE ALL ON FUNCTION forum.is_caller_banned() FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION forum.is_caller_banned() TO authenticated, service_role;

ALTER POLICY threads_author_insert ON forum.threads
    WITH CHECK ((author_id = (SELECT auth.uid()))
                AND (status = ANY (ARRAY['active'::forum.thread_status, 'draft'::forum.thread_status, 'scheduled'::forum.thread_status]))
                AND (NOT forum.is_caller_banned()));

ALTER POLICY comments_author_insert ON forum.comments
    WITH CHECK ((author_id = (SELECT auth.uid()))
                AND (NOT forum.is_caller_banned()));

REVOKE EXECUTE ON FUNCTION forum.is_user_banned(uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION forum.is_user_banned(uuid) TO service_role;

NOTIFY pgrst, 'reload schema';

-- migrate:down

GRANT EXECUTE ON FUNCTION forum.is_user_banned(uuid) TO authenticated;

ALTER POLICY comments_author_insert ON forum.comments
    WITH CHECK ((author_id = (SELECT auth.uid()))
                AND (NOT forum.is_user_banned((SELECT auth.uid()))));

ALTER POLICY threads_author_insert ON forum.threads
    WITH CHECK ((author_id = (SELECT auth.uid()))
                AND (status = ANY (ARRAY['active'::forum.thread_status, 'draft'::forum.thread_status, 'scheduled'::forum.thread_status]))
                AND (NOT forum.is_user_banned((SELECT auth.uid()))));

DROP FUNCTION IF EXISTS forum.is_caller_banned();

NOTIFY pgrst, 'reload schema';
