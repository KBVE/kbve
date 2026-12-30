-- Companion test fixtures for 20261227125216_realtime_removed.
-- Run via: ./test-migration.sh 20261227125216_realtime_removed
--
-- After up, nothing of Realtime's own is left and what others use still is.
-- After down, the table, its policies and the four functions are back.

-- SEED

INSERT INTO public.realtime_messages (topic, payload) VALUES ('topictest', '{"k":1}'::jsonb);

CREATE SCHEMA IF NOT EXISTS _realtime;
CREATE TABLE IF NOT EXISTS _realtime.tenants (id uuid PRIMARY KEY, external_id text);

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_publication WHERE pubname = 'supabase_realtime') THEN
        CREATE PUBLICATION supabase_realtime;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_publication WHERE pubname = 'supabase_realtime_messages_publication') THEN
        CREATE PUBLICATION supabase_realtime_messages_publication;
    END IF;
END
$$;

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF to_regclass('public.realtime_messages') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: public.realtime_messages is still there';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_proc WHERE pronamespace = 'public'::regnamespace
                AND proname IN ('cleanup_old_realtime_messages', 'get_active_realtime_topics',
                                'get_user_accessible_topics', 'send_system_message')) THEN
        RAISE EXCEPTION 'fail: a realtime helper is still there';
    END IF;
    IF to_regnamespace('_realtime') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: the _realtime schema is still there';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_publication WHERE pubname = 'supabase_realtime_messages_publication') THEN
        RAISE EXCEPTION 'fail: the messages publication is still there';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_publication WHERE pubname = 'supabase_realtime') THEN
        RAISE EXCEPTION 'fail: the supabase_realtime publication should be left alone';
    END IF;
    IF to_regprocedure('public.update_updated_at_column()') IS NULL THEN
        RAISE EXCEPTION 'fail: update_updated_at_column() should be left alone';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regclass('public.realtime_messages') IS NULL OR to_regnamespace('_realtime') IS NULL THEN
        RAISE EXCEPTION 'fail: down did not restore the table and the _realtime schema';
    END IF;
    IF NOT (SELECT relrowsecurity FROM pg_class WHERE oid = 'public.realtime_messages'::regclass) THEN
        RAISE EXCEPTION 'fail: down restored the table without row level security';
    END IF;
    IF (SELECT count(*) FROM pg_policies WHERE schemaname = 'public' AND tablename = 'realtime_messages') <> 5 THEN
        RAISE EXCEPTION 'fail: down did not restore the five policies';
    END IF;
    IF to_regprocedure('public.cleanup_old_realtime_messages(integer)') IS NULL
       OR to_regprocedure('public.get_active_realtime_topics(integer)') IS NULL
       OR to_regprocedure('public.get_user_accessible_topics()') IS NULL
       OR to_regprocedure('public.send_system_message(text,jsonb)') IS NULL THEN
        RAISE EXCEPTION 'fail: down did not restore the four functions';
    END IF;
    IF has_function_privilege('authenticated', 'public.send_system_message(text,jsonb)', 'EXECUTE')
       OR has_table_privilege('anon', 'public.realtime_messages', 'SELECT') THEN
        RAISE EXCEPTION 'fail: down opened what was closed';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_publication_tables WHERE pubname = 'supabase_realtime'
                    AND schemaname = 'public' AND tablename = 'realtime_messages') THEN
        RAISE EXCEPTION 'fail: down did not publish the table again';
    END IF;
END
$$;
