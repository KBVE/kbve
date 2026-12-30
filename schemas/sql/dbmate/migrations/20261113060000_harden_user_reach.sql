-- migrate:up

-- ============================================================
-- Narrows what a signed-in user, or anyone with the anon key, can reach.
-- Follows 20261113020000; findings from security-audit-2026-11 db-a/db-b.
--
-- - profile.is_blocked_by answered "did A block B" for any pair over RPC,
--   which the friend flow hides on purpose. The friendships policy needs it
--   evaluated as the reader, so it moves to profile_rls, a schema PostgREST
--   does not serve, and the profile one is kept for SECURITY DEFINER callers.
-- - profile.user_id_for_username and forum.is_staff(uuid) were callable by
--   any signed-in user; only functions running as their owner use them.
-- - realtime_messages let every signed-in user read every topic, and anon
--   and authenticated held TRUNCATE, which RLS does not stop.
-- - pg_net could be told to send HTTP requests by anon and authenticated,
--   and its queue was writable by PUBLIC. Its worker runs as postgres.
-- - supabase_functions.hooks and .migrations granted everything to anon and
--   authenticated with RLS off. No trigger calls the hooks.
-- - pg_durable's _duroxide functions were executable by PUBLIC. Its worker
--   runs as supabase_admin.
-- - GraphQL was open to anon and authenticated; no client uses it.
-- - RLS was off on inventory, gh and wallet firecracker tables, kept closed
--   only by having no grants. store_api_owner reads inventory.item and
--   inventory.transition and does not bypass RLS, so it gets a policy.
-- ============================================================

CREATE SCHEMA profile_rls;
REVOKE ALL ON SCHEMA profile_rls FROM PUBLIC;
GRANT USAGE ON SCHEMA profile_rls TO authenticated, service_role;

CREATE FUNCTION profile_rls.is_blocked_by(p_blocked_id UUID, p_blocker_id UUID)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1
          FROM profile.blocks AS bl
         WHERE bl.blocker_id = p_blocker_id
           AND bl.blocked_id = p_blocked_id
    );
$$;
REVOKE ALL ON FUNCTION profile_rls.is_blocked_by(UUID, UUID) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION profile_rls.is_blocked_by(UUID, UUID) TO authenticated, service_role;

ALTER POLICY friendships_participant_read ON profile.friendships
    USING (
        ((SELECT auth.uid()) = low_user_id OR (SELECT auth.uid()) = high_user_id)
        AND NOT profile_rls.is_blocked_by(
            (SELECT auth.uid()),
            CASE WHEN low_user_id = (SELECT auth.uid()) THEN high_user_id ELSE low_user_id END)
    );

REVOKE ALL ON FUNCTION profile.is_blocked_by(UUID, UUID) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION profile.user_id_for_username(TEXT) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION forum.is_staff(UUID) FROM PUBLIC, anon, authenticated;

DO $$
BEGIN
    IF to_regclass('public.realtime_messages') IS NOT NULL THEN
        DROP POLICY IF EXISTS "authenticated_users_read_messages" ON public.realtime_messages;
        CREATE POLICY "users_read_own_messages" ON public.realtime_messages
            FOR SELECT TO authenticated USING ((SELECT auth.uid()) = user_id);
        REVOKE ALL ON TABLE public.realtime_messages FROM anon;
        REVOKE TRUNCATE, REFERENCES, TRIGGER ON TABLE public.realtime_messages FROM authenticated;
        REVOKE ALL ON SEQUENCE public.realtime_messages_id_seq FROM anon;
    END IF;
END;
$$;

DO $$
DECLARE
    r RECORD;
    t TEXT;
BEGIN
    IF to_regnamespace('net') IS NOT NULL THEN
        REVOKE ALL ON SCHEMA net FROM PUBLIC, anon, authenticated;
        FOR r IN SELECT p.oid::regprocedure AS fn FROM pg_proc p WHERE p.pronamespace = 'net'::regnamespace LOOP
            EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', r.fn);
        END LOOP;
        FOR r IN SELECT c.oid::regclass AS rel, c.relkind FROM pg_class c
                  WHERE c.relnamespace = 'net'::regnamespace AND c.relkind IN ('r', 'u', 'S') LOOP
            IF r.relkind = 'S' THEN
                EXECUTE format('REVOKE ALL ON SEQUENCE %s FROM PUBLIC, anon, authenticated', r.rel);
            ELSE
                EXECUTE format('REVOKE ALL ON TABLE %s FROM PUBLIC, anon, authenticated', r.rel);
            END IF;
        END LOOP;
    END IF;

    IF to_regnamespace('supabase_functions') IS NOT NULL THEN
        FOR r IN SELECT c.oid::regclass AS rel, c.relkind FROM pg_class c
                  WHERE c.relnamespace = 'supabase_functions'::regnamespace AND c.relkind IN ('r', 'S') LOOP
            IF r.relkind = 'S' THEN
                EXECUTE format('REVOKE ALL ON SEQUENCE %s FROM anon, authenticated', r.rel);
            ELSE
                EXECUTE format('REVOKE ALL ON TABLE %s FROM anon, authenticated', r.rel);
            END IF;
        END LOOP;
    END IF;

    IF to_regnamespace('_duroxide') IS NOT NULL THEN
        REVOKE ALL ON SCHEMA _duroxide FROM PUBLIC;
        FOR r IN SELECT p.oid::regprocedure AS fn FROM pg_proc p WHERE p.pronamespace = '_duroxide'::regnamespace LOOP
            EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', r.fn);
        END LOOP;
    END IF;

    IF to_regprocedure('graphql_public.graphql(text,text,jsonb,jsonb)') IS NOT NULL THEN
        REVOKE ALL ON FUNCTION graphql_public.graphql(TEXT, TEXT, JSONB, JSONB) FROM PUBLIC, anon, authenticated;
    END IF;

    FOREACH t IN ARRAY ARRAY['gh.comment_mirror', 'gh.issue', 'gh.issue_event', 'gh.requeue_audit',
                     'wallet.firecracker_hold', 'wallet.firecracker_deployment',
                     'inventory.item', 'inventory.bridge_request', 'inventory.bridge_receipt',
                     'inventory.bridge_secret', 'inventory.account_security', 'inventory.transition'] LOOP
        CONTINUE WHEN to_regclass(t) IS NULL;
        EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', t);
        IF has_table_privilege('store_api_owner', t, 'SELECT') THEN
            EXECUTE format('CREATE POLICY store_api_owner_reads ON %s FOR SELECT TO store_api_owner USING (true)', t);
        END IF;
        IF has_table_privilege('store_api_owner', t, 'INSERT') THEN
            EXECUTE format('CREATE POLICY store_api_owner_writes ON %s FOR INSERT TO store_api_owner WITH CHECK (true)', t);
        END IF;
    END LOOP;
END;
$$;

-- migrate:down

DO $$
DECLARE
    r RECORD;
    t TEXT;
BEGIN
    FOREACH t IN ARRAY ARRAY['gh.comment_mirror', 'gh.issue', 'gh.issue_event', 'gh.requeue_audit',
                     'wallet.firecracker_hold', 'wallet.firecracker_deployment',
                     'inventory.item', 'inventory.bridge_request', 'inventory.bridge_receipt',
                     'inventory.bridge_secret', 'inventory.account_security', 'inventory.transition'] LOOP
        CONTINUE WHEN to_regclass(t) IS NULL;
        EXECUTE format('DROP POLICY IF EXISTS store_api_owner_reads ON %s', t);
        EXECUTE format('DROP POLICY IF EXISTS store_api_owner_writes ON %s', t);
        EXECUTE format('ALTER TABLE %s DISABLE ROW LEVEL SECURITY', t);
    END LOOP;

    IF to_regprocedure('graphql_public.graphql(text,text,jsonb,jsonb)') IS NOT NULL THEN
        GRANT EXECUTE ON FUNCTION graphql_public.graphql(TEXT, TEXT, JSONB, JSONB) TO PUBLIC, anon, authenticated;
    END IF;

    IF to_regnamespace('_duroxide') IS NOT NULL THEN
        GRANT USAGE ON SCHEMA _duroxide TO PUBLIC;
        FOR r IN SELECT p.oid::regprocedure AS fn FROM pg_proc p WHERE p.pronamespace = '_duroxide'::regnamespace LOOP
            EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO PUBLIC', r.fn);
        END LOOP;
    END IF;

    IF to_regnamespace('supabase_functions') IS NOT NULL THEN
        FOR r IN SELECT c.oid::regclass AS rel, c.relkind FROM pg_class c
                  WHERE c.relnamespace = 'supabase_functions'::regnamespace AND c.relkind IN ('r', 'S') LOOP
            IF r.relkind = 'S' THEN
                EXECUTE format('GRANT ALL ON SEQUENCE %s TO anon, authenticated', r.rel);
            ELSE
                EXECUTE format('GRANT ALL ON TABLE %s TO anon, authenticated', r.rel);
            END IF;
        END LOOP;
    END IF;

    IF to_regnamespace('net') IS NOT NULL THEN
        GRANT USAGE ON SCHEMA net TO PUBLIC, anon, authenticated;
        FOR r IN SELECT p.oid::regprocedure AS fn, p.proname FROM pg_proc p WHERE p.pronamespace = 'net'::regnamespace LOOP
            IF r.proname IN ('http_get', 'http_post') THEN
                EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO anon, authenticated', r.fn);
            ELSE
                EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO PUBLIC', r.fn);
            END IF;
        END LOOP;
        FOR r IN SELECT c.oid::regclass AS rel, c.relkind FROM pg_class c
                  WHERE c.relnamespace = 'net'::regnamespace AND c.relkind IN ('r', 'u', 'S') LOOP
            IF r.relkind = 'S' THEN
                EXECUTE format('GRANT ALL ON SEQUENCE %s TO PUBLIC', r.rel);
            ELSE
                EXECUTE format('GRANT ALL ON TABLE %s TO PUBLIC', r.rel);
            END IF;
        END LOOP;
    END IF;

    IF to_regclass('public.realtime_messages') IS NOT NULL THEN
        GRANT ALL ON SEQUENCE public.realtime_messages_id_seq TO anon;
        GRANT TRUNCATE, REFERENCES, TRIGGER ON TABLE public.realtime_messages TO authenticated;
        GRANT ALL ON TABLE public.realtime_messages TO anon;
        DROP POLICY IF EXISTS "users_read_own_messages" ON public.realtime_messages;
        CREATE POLICY "authenticated_users_read_messages" ON public.realtime_messages
            FOR SELECT TO authenticated USING (true);
    END IF;
END;
$$;

GRANT EXECUTE ON FUNCTION forum.is_staff(UUID) TO authenticated;
GRANT EXECUTE ON FUNCTION profile.user_id_for_username(TEXT) TO authenticated;
GRANT EXECUTE ON FUNCTION profile.is_blocked_by(UUID, UUID) TO authenticated;

ALTER POLICY friendships_participant_read ON profile.friendships
    USING (
        ((SELECT auth.uid()) = low_user_id OR (SELECT auth.uid()) = high_user_id)
        AND NOT profile.is_blocked_by(
            (SELECT auth.uid()),
            CASE WHEN low_user_id = (SELECT auth.uid()) THEN high_user_id ELSE low_user_id END)
    );

DROP FUNCTION profile_rls.is_blocked_by(UUID, UUID);
DROP SCHEMA profile_rls;
