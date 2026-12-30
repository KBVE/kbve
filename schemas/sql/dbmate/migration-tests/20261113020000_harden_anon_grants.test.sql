-- Companion test fixtures for 20261113020000_harden_anon_grants.
-- Run via: ./test-migration.sh 20261113020000_harden_anon_grants
--
-- After up, nothing PostgREST serves runs as its owner for anon unless it is
-- meant to; the kilobase extension's relations are closed to anon; a signed-in
-- user keeps only their own realtime rows. After down, the old grants return.

-- SEED

-- The realtime and tracker objects exist on prod but were made outside these
-- migrations; stand-ins with prod's signatures, grants and policies let the
-- replica prove both directions.
CREATE SCHEMA IF NOT EXISTS tracker;

DO $$
BEGIN
    IF to_regclass('public.realtime_messages') IS NULL THEN
        CREATE TABLE public.realtime_messages (
            id BIGSERIAL PRIMARY KEY,
            topic TEXT NOT NULL,
            user_id UUID,
            message_type TEXT NOT NULL DEFAULT 'broadcast',
            payload JSONB,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        ALTER TABLE public.realtime_messages ENABLE ROW LEVEL SECURITY;
        CREATE POLICY "users_update_own_messages" ON public.realtime_messages
            FOR UPDATE TO authenticated USING ((SELECT auth.uid()) = user_id)
            WITH CHECK ((SELECT auth.uid()) = user_id);
        CREATE POLICY "users_delete_own_messages" ON public.realtime_messages
            FOR DELETE TO authenticated USING ((SELECT auth.uid()) = user_id);
        CREATE POLICY "authenticated_users_update_messages" ON public.realtime_messages
            FOR UPDATE TO authenticated USING (true) WITH CHECK (true);
        CREATE POLICY "authenticated_users_delete_messages" ON public.realtime_messages
            FOR DELETE TO authenticated USING (true);
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION public.cleanup_old_realtime_messages(p_days INTEGER DEFAULT 7)
RETURNS INTEGER LANGUAGE sql SECURITY DEFINER SET search_path = '' AS $$ SELECT 0 $$;
CREATE OR REPLACE FUNCTION public.get_active_realtime_topics(p_minutes INTEGER DEFAULT 60)
RETURNS SETOF TEXT LANGUAGE sql SECURITY DEFINER SET search_path = '' AS $$ SELECT NULL::TEXT WHERE false $$;
CREATE OR REPLACE FUNCTION public.get_user_accessible_topics()
RETURNS SETOF TEXT LANGUAGE sql SECURITY DEFINER SET search_path = '' AS $$ SELECT NULL::TEXT WHERE false $$;
CREATE OR REPLACE FUNCTION public.send_system_message(p_topic TEXT, p_payload JSONB)
RETURNS VOID LANGUAGE sql SECURITY DEFINER SET search_path = '' AS $$ SELECT $$;
GRANT EXECUTE ON FUNCTION public.cleanup_old_realtime_messages(INTEGER), public.get_active_realtime_topics(INTEGER),
    public.get_user_accessible_topics(), public.send_system_message(TEXT, JSONB) TO PUBLIC, anon, authenticated;

DO $$
BEGIN
    IF to_regprocedure('tracker.find_users_by_email_pattern(text,integer)') IS NULL THEN
        CREATE FUNCTION tracker.find_users_by_email_pattern(p_pattern TEXT, p_limit INTEGER)
        RETURNS SETOF UUID LANGUAGE sql SECURITY DEFINER SET search_path = '' AS 'SELECT NULL::UUID WHERE false';
    END IF;
    IF to_regprocedure('tracker.find_user_by_discord_id(text)') IS NULL THEN
        CREATE FUNCTION tracker.find_user_by_discord_id(p_id TEXT)
        RETURNS UUID LANGUAGE sql SECURITY DEFINER SET search_path = '' AS 'SELECT NULL::UUID';
    END IF;
END;
$$;
GRANT EXECUTE ON FUNCTION tracker.find_users_by_email_pattern(TEXT, INTEGER), tracker.find_user_by_discord_id(TEXT) TO PUBLIC;
GRANT EXECUTE ON FUNCTION tracker.find_user_by_discord_id(TEXT) TO service_role;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_open TEXT;
BEGIN
    -- Anything SECURITY DEFINER that anon can run in a schema
    -- PostgREST serves. Trigger functions cannot be called, extension members
    -- are not ours, and the list below is public by design.
    SELECT string_agg(p.oid::regprocedure::text, ', ' ORDER BY 1) INTO v_open
      FROM pg_proc p
      JOIN pg_namespace n ON n.oid = p.pronamespace
     WHERE p.prosecdef
       AND n.nspname IN ('public', 'storage', 'graphql_public', 'tracker', 'profile', 'rentearth',
                         'meme', 'discordsh', 'forum', 'mc', 'gh', 'authz')
       AND p.prorettype <> 'trigger'::regtype
       AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.objid = p.oid AND d.deptype = 'e')
       AND has_function_privilege('anon', p.oid, 'EXECUTE')
       AND p.oid::regprocedure::text NOT IN (
           'proxy_market_list_active_readonly(integer,timestamp with time zone,bigint)',
           'proxy_market_listing_detail_readonly(bigint)',
           'proxy_store_catalog_readonly(integer,timestamp with time zone,uuid)',
           'proxy_store_product_detail_readonly(text)');
    IF v_open IS NOT NULL THEN
        RAISE EXCEPTION 'fail: SECURITY DEFINER functions open to anon: %', v_open;
    END IF;

    IF has_function_privilege('anon', 'discordsh.service_load_profile(bigint)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'discordsh.service_load_profile(bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_load_profile is still callable without the service role';
    END IF;
    IF NOT has_function_privilege('service_role', 'discordsh.service_load_profile(bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: the bot lost service_load_profile';
    END IF;

    SELECT string_agg(c.relname, ', ') INTO v_open
      FROM pg_depend d
      JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
      JOIN pg_class c ON c.oid = d.objid
     WHERE d.classid = 'pg_class'::regclass AND d.deptype = 'e'
       AND c.relkind IN ('r', 'S', 'v', 'm')
       AND (CASE WHEN c.relkind = 'S'
                 THEN has_sequence_privilege('anon', c.oid, 'USAGE')
                      OR has_sequence_privilege('authenticated', c.oid, 'USAGE')
                 ELSE has_table_privilege('anon', c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE')
                      OR has_table_privilege('authenticated', c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE')
            END
            OR (c.relkind = 'r' AND NOT c.relrowsecurity));
    IF v_open IS NOT NULL THEN
        RAISE EXCEPTION 'fail: kilobase relations still open: %', v_open;
    END IF;

    SELECT string_agg(p.proname, ', ') INTO v_open
      FROM pg_depend d
      JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
      JOIN pg_proc p ON p.oid = d.objid
     WHERE d.classid = 'pg_proc'::regclass AND d.deptype = 'e'
       AND NOT EXISTS (SELECT 1 FROM pg_type t
                        WHERE p.oid IN (t.typinput, t.typoutput, t.typreceive, t.typsend))
       AND (has_function_privilege('public', p.oid, 'EXECUTE')
            OR has_function_privilege('anon', p.oid, 'EXECUTE')
            OR has_function_privilege('authenticated', p.oid, 'EXECUTE'));
    IF v_open IS NOT NULL THEN
        RAISE EXCEPTION 'fail: kilobase functions still open: %', v_open;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_policies
                WHERE schemaname = 'public' AND tablename = 'realtime_messages'
                  AND 'authenticated' = ANY (roles) AND cmd IN ('UPDATE', 'DELETE')
                  AND qual = 'true') THEN
        RAISE EXCEPTION 'fail: a signed-in user can still change every realtime message';
    END IF;
    IF (SELECT count(*) FROM pg_policies
         WHERE schemaname = 'public' AND tablename = 'realtime_messages'
           AND policyname IN ('users_update_own_messages', 'users_delete_own_messages')) <> 2 THEN
        RAISE EXCEPTION 'fail: the per-owner realtime policies are gone';
    END IF;

    IF has_function_privilege('public', 'tracker.find_users_by_email_pattern(text,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: tracker functions are still executable by PUBLIC';
    END IF;
    IF NOT has_function_privilege('service_role', 'tracker.find_user_by_discord_id(text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: the service role lost tracker';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF NOT has_function_privilege('anon', 'discordsh.service_load_profile(bigint)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore service_load_profile''s PUBLIC grant';
    END IF;
    IF NOT has_table_privilege('anon', 'public.matview_refresh_jobs', 'INSERT') THEN
        RAISE EXCEPTION 'fail: down did not restore the kilobase grants';
    END IF;
    IF (SELECT relrowsecurity FROM pg_class WHERE oid = 'public.matview_refresh_jobs'::regclass) THEN
        RAISE EXCEPTION 'fail: down left RLS on the kilobase tables';
    END IF;
    IF NOT has_function_privilege('anon', 'public.register_matview_refresh(text,text,integer,text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore the kilobase function grants';
    END IF;
    IF has_function_privilege('public', 'public.kilobase_try_refresh(text,text,boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down gave PUBLIC the refresh helper the extension keeps from it';
    END IF;
    IF NOT has_function_privilege('anon', 'public.send_system_message(text,jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore the realtime helpers';
    END IF;
    IF (SELECT count(*) FROM pg_policies
         WHERE schemaname = 'public' AND tablename = 'realtime_messages'
           AND policyname IN ('authenticated_users_update_messages', 'authenticated_users_delete_messages')) <> 2 THEN
        RAISE EXCEPTION 'fail: down did not restore the realtime policies';
    END IF;
    IF NOT has_function_privilege('public', 'tracker.find_users_by_email_pattern(text,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore tracker''s PUBLIC grant';
    END IF;
    IF has_function_privilege('anon', 'public.user_search(text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down gave anon the pg_shadow reader back';
    END IF;
END;
$$;
