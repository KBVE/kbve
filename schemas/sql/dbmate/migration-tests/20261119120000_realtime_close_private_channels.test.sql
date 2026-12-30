-- Companion test fixtures for 20261119120000_realtime_close_private_channels.
-- Run via: ./test-migration.sh 20261119120000_realtime_close_private_channels
--
-- After up, anon and authenticated hold no realtime.messages policy that is
-- open to every channel, service_role keeps full access, and the four public
-- realtime helpers pin search_path. After down, prod's policies are back.

-- SEED

-- realtime.messages and the helpers exist on prod but were made outside these
-- migrations (Realtime's own migrations and the Studio); stand-ins with prod's
-- shape, grants and policies let the replica prove both directions.
CREATE SCHEMA IF NOT EXISTS realtime;

DO $$
BEGIN
    IF to_regclass('realtime.messages') IS NULL THEN
        CREATE TABLE realtime.messages (
            id BIGSERIAL PRIMARY KEY,
            topic TEXT NOT NULL,
            extension TEXT NOT NULL,
            payload JSONB,
            private BOOLEAN DEFAULT false,
            inserted_at TIMESTAMPTZ NOT NULL DEFAULT now()
        );
        ALTER TABLE realtime.messages ENABLE ROW LEVEL SECURITY;
        GRANT SELECT, INSERT, UPDATE ON realtime.messages TO anon, authenticated, service_role;
    END IF;
END
$$;

DROP POLICY IF EXISTS "Allow Anon Presence" ON realtime.messages;
DROP POLICY IF EXISTS "Service Role All" ON realtime.messages;
DROP POLICY IF EXISTS "service role has full access to broadcast messages" ON realtime.messages;
DROP POLICY IF EXISTS "authenticated users can read broadcast messages" ON realtime.messages;
DROP POLICY IF EXISTS "authenticated users can insert broadcast messagesAllow pushing " ON realtime.messages;
DROP POLICY IF EXISTS "Allow pushing broadcasts for authenticated users only" ON realtime.messages;
CREATE POLICY "Allow Anon Presence" ON realtime.messages
    FOR SELECT TO authenticated, anon, service_role USING (extension = 'presence');
CREATE POLICY "Service Role All" ON realtime.messages
    FOR SELECT TO service_role USING (true);
CREATE POLICY "service role has full access to broadcast messages" ON realtime.messages
    FOR ALL TO authenticated, anon, service_role USING (true) WITH CHECK (true);
CREATE POLICY "authenticated users can read broadcast messages" ON realtime.messages
    FOR SELECT TO authenticated, anon USING (true);
CREATE POLICY "authenticated users can insert broadcast messagesAllow pushing " ON realtime.messages
    FOR INSERT TO authenticated, anon WITH CHECK (true);
CREATE POLICY "Allow pushing broadcasts for authenticated users only" ON realtime.messages
    FOR INSERT TO authenticated, anon WITH CHECK (extension = 'broadcast');

DO $$
BEGIN
    IF to_regclass('public.realtime_messages') IS NULL THEN
        CREATE TABLE public.realtime_messages (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            topic TEXT NOT NULL,
            user_id UUID,
            message_type TEXT NOT NULL DEFAULT 'broadcast',
            payload JSONB,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        );
    END IF;
END
$$;

-- Prod's bodies, without search_path, so up has something to pin.
DROP FUNCTION IF EXISTS public.cleanup_old_realtime_messages(integer);
DROP FUNCTION IF EXISTS public.get_active_realtime_topics(integer);
DROP FUNCTION IF EXISTS public.get_user_accessible_topics();
DROP FUNCTION IF EXISTS public.send_system_message(text, jsonb);

CREATE FUNCTION public.cleanup_old_realtime_messages(retention_days integer DEFAULT 7)
RETURNS integer LANGUAGE plpgsql SECURITY DEFINER AS $fn$
DECLARE deleted_count INTEGER;
BEGIN
    DELETE FROM public.realtime_messages WHERE created_at < NOW() - INTERVAL '1 day' * retention_days;
    GET DIAGNOSTICS deleted_count = ROW_COUNT;
    RETURN deleted_count;
END;
$fn$;

CREATE FUNCTION public.get_active_realtime_topics(since_minutes integer DEFAULT 60)
RETURNS TABLE(topic text, message_count bigint, unique_users bigint, last_activity timestamptz)
LANGUAGE plpgsql SECURITY DEFINER AS $fn$
BEGIN
    RETURN QUERY
    SELECT rm.topic, COUNT(*), COUNT(DISTINCT rm.user_id), MAX(rm.created_at)
    FROM public.realtime_messages rm
    WHERE rm.created_at >= NOW() - INTERVAL '1 minute' * since_minutes
    GROUP BY rm.topic ORDER BY 4 DESC;
END;
$fn$;

CREATE FUNCTION public.get_user_accessible_topics()
RETURNS TABLE(topic text) LANGUAGE plpgsql SECURITY DEFINER AS $fn$
BEGIN
    RETURN QUERY
    SELECT DISTINCT rm.topic FROM public.realtime_messages rm
    WHERE rm.created_at >= NOW() - INTERVAL '1 day' ORDER BY rm.topic;
END;
$fn$;

CREATE FUNCTION public.send_system_message(target_topic text, message_payload jsonb)
RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER AS $fn$
DECLARE message_id UUID;
BEGIN
    INSERT INTO public.realtime_messages (topic, user_id, payload, message_type)
    VALUES (target_topic, NULL, message_payload, 'system')
    RETURNING id INTO message_id;
    RETURN message_id;
END;
$fn$;

REVOKE ALL ON FUNCTION public.cleanup_old_realtime_messages(integer), public.get_active_realtime_topics(integer),
    public.get_user_accessible_topics(), public.send_system_message(text, jsonb) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.cleanup_old_realtime_messages(integer), public.get_active_realtime_topics(integer),
    public.get_user_accessible_topics(), public.send_system_message(text, jsonb) TO service_role;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_open INT;
BEGIN
    SELECT count(*) INTO v_open
    FROM pg_policy p
    WHERE p.polrelid = 'realtime.messages'::regclass
      AND (p.polroles && ARRAY['anon'::regrole::oid, 'authenticated'::regrole::oid])
      AND (coalesce(pg_get_expr(p.polqual, p.polrelid), '') = 'true'
           OR coalesce(pg_get_expr(p.polwithcheck, p.polrelid), '') = 'true'
           OR p.polcmd = 'a');
    IF v_open <> 0 THEN
        RAISE EXCEPTION 'fail: % realtime.messages policies still open every channel to anon/authenticated', v_open;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_policy p
        WHERE p.polrelid = 'realtime.messages'::regclass
          AND p.polname = 'service role has full access to broadcast messages'
          AND p.polcmd = '*'
          AND p.polroles = ARRAY['service_role'::regrole::oid]
    ) THEN
        RAISE EXCEPTION 'fail: service_role lost full access to realtime.messages';
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_policy WHERE polrelid = 'realtime.messages'::regclass AND polname = 'Allow Anon Presence') THEN
        RAISE EXCEPTION 'fail: the presence policy should be left alone';
    END IF;
END
$$;

DO $$
DECLARE
    v_unpinned INT;
BEGIN
    SELECT count(*) INTO v_unpinned
    FROM pg_proc p
    WHERE p.oid IN (
        'public.cleanup_old_realtime_messages(integer)'::regprocedure,
        'public.get_active_realtime_topics(integer)'::regprocedure,
        'public.get_user_accessible_topics()'::regprocedure,
        'public.send_system_message(text,jsonb)'::regprocedure
    )
      AND NOT coalesce(p.proconfig, '{}') @> ARRAY['search_path=""'];
    IF v_unpinned <> 0 THEN
        RAISE EXCEPTION 'fail: % realtime helpers still have a mutable search_path', v_unpinned;
    END IF;
END
$$;

-- The pinned bodies still work.
DO $$
DECLARE
    v_id UUID;
    v_n INT;
BEGIN
    -- Another migration's test leaves a stand-in with a BIGSERIAL id; prod's
    -- is a uuid, which send_system_message returns, so it is called only there.
    IF (SELECT format_type(atttypid, atttypmod) FROM pg_attribute
        WHERE attrelid = 'public.realtime_messages'::regclass AND attname = 'id') = 'uuid' THEN
        v_id := public.send_system_message('audit-test', '{"k":1}'::jsonb);
        IF v_id IS NULL THEN
            RAISE EXCEPTION 'fail: send_system_message returned no id';
        END IF;
    ELSE
        INSERT INTO public.realtime_messages (topic, payload) VALUES ('audit-test', '{"k":1}'::jsonb);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM public.get_user_accessible_topics() t WHERE t.topic = 'audit-test') THEN
        RAISE EXCEPTION 'fail: get_user_accessible_topics lost the topic';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM public.get_active_realtime_topics(60) t WHERE t.topic = 'audit-test') THEN
        RAISE EXCEPTION 'fail: get_active_realtime_topics lost the topic';
    END IF;
    v_n := public.cleanup_old_realtime_messages(0);
    DELETE FROM public.realtime_messages WHERE topic = 'audit-test';
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF (SELECT count(*) FROM pg_policy WHERE polrelid = 'realtime.messages'::regclass
          AND polname IN (
            'service role has full access to broadcast messages',
            'authenticated users can read broadcast messages',
            'authenticated users can insert broadcast messagesAllow pushing ',
            'Allow pushing broadcasts for authenticated users only')) <> 4 THEN
        RAISE EXCEPTION 'fail: down did not restore prod''s four policies';
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE oid = 'public.send_system_message(text,jsonb)'::regprocedure
          AND proconfig IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'fail: down left search_path pinned';
    END IF;
END
$$;
