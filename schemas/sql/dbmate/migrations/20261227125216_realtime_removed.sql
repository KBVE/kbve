-- migrate:up

-- Supabase Realtime is retired (#173). The `realtime` schema and the
-- `supabase_realtime` publication belong to the Supabase image and stay.
-- public.update_updated_at_column() stays too: the down section needs it.

-- The table's foreign key makes the drop lock auth.users. Fail rather than queue sign-ins.
SET LOCAL lock_timeout = '2s';

DO $mig$
BEGIN
    IF to_regclass('public.realtime_messages') IS NOT NULL THEN
        LOCK TABLE public.realtime_messages IN ACCESS EXCLUSIVE MODE;
        IF EXISTS (SELECT 1 FROM public.realtime_messages WHERE topic IS DISTINCT FROM 'topictest') THEN
            RAISE EXCEPTION 'public.realtime_messages holds more than its test messages';
        END IF;
    END IF;
END
$mig$;

DROP FUNCTION IF EXISTS public.cleanup_old_realtime_messages(integer);
DROP FUNCTION IF EXISTS public.get_active_realtime_topics(integer);
DROP FUNCTION IF EXISTS public.get_user_accessible_topics();
DROP FUNCTION IF EXISTS public.send_system_message(text, jsonb);
DROP TABLE IF EXISTS public.realtime_messages;

DROP PUBLICATION IF EXISTS supabase_realtime_messages_publication;
DROP SCHEMA IF EXISTS _realtime CASCADE;

-- migrate:down

-- The table and functions come back as 20261126203846 made them, without the
-- test messages. Realtime fills `_realtime` and makes its own publication when
-- it starts; it needs only the empty schema.
SET LOCAL lock_timeout = '2s';

CREATE SCHEMA IF NOT EXISTS _realtime AUTHORIZATION postgres;

DO $mig$
BEGIN
    IF to_regclass('public.realtime_messages') IS NULL THEN
        CREATE TABLE public.realtime_messages (
            id bigserial NOT NULL,
            topic text NOT NULL,
            user_id uuid,
            payload jsonb,
            message_type text DEFAULT 'broadcast'::text,
            created_at timestamp with time zone DEFAULT now(),
            updated_at timestamp with time zone DEFAULT now(),
            CONSTRAINT realtime_messages_pkey PRIMARY KEY (id),
            CONSTRAINT realtime_messages_user_id_fkey FOREIGN KEY (user_id) REFERENCES auth.users(id)
        );
        ALTER TABLE ONLY public.realtime_messages REPLICA IDENTITY FULL;
        CREATE INDEX idx_realtime_messages_created_at ON public.realtime_messages USING btree (created_at DESC);
        CREATE INDEX idx_realtime_messages_topic ON public.realtime_messages USING btree (topic);
        CREATE INDEX idx_realtime_messages_type_topic ON public.realtime_messages USING btree (message_type, topic);
        CREATE INDEX idx_realtime_messages_user_id ON public.realtime_messages USING btree (user_id);
        CREATE TRIGGER update_realtime_messages_updated_at BEFORE UPDATE ON public.realtime_messages
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
        ALTER TABLE public.realtime_messages ENABLE ROW LEVEL SECURITY;
        CREATE POLICY authenticated_users_insert_messages ON public.realtime_messages FOR INSERT TO authenticated WITH CHECK ((( SELECT auth.uid() AS uid) = user_id));
        CREATE POLICY service_role_full_access ON public.realtime_messages TO service_role USING (true) WITH CHECK (true);
        CREATE POLICY users_delete_own_messages ON public.realtime_messages FOR DELETE TO authenticated USING ((( SELECT auth.uid() AS uid) = user_id));
        CREATE POLICY users_read_own_messages ON public.realtime_messages FOR SELECT TO authenticated USING ((( SELECT auth.uid() AS uid) = user_id));
        CREATE POLICY users_update_own_messages ON public.realtime_messages FOR UPDATE TO authenticated USING ((( SELECT auth.uid() AS uid) = user_id)) WITH CHECK ((( SELECT auth.uid() AS uid) = user_id));
        ALTER TABLE public.realtime_messages OWNER TO supabase_admin;
        GRANT ALL ON TABLE public.realtime_messages TO postgres, service_role;
        GRANT SELECT, INSERT, DELETE, MAINTAIN, UPDATE ON TABLE public.realtime_messages TO authenticated;
        GRANT ALL ON SEQUENCE public.realtime_messages_id_seq TO postgres, authenticated, service_role;
        IF to_regrole('windmill_user') IS NOT NULL THEN
            GRANT ALL ON TABLE public.realtime_messages TO windmill_user;
            GRANT ALL ON SEQUENCE public.realtime_messages_id_seq TO windmill_user;
        END IF;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_publication WHERE pubname = 'supabase_realtime')
       AND NOT EXISTS (SELECT 1 FROM pg_publication_tables WHERE pubname = 'supabase_realtime'
                        AND schemaname = 'public' AND tablename = 'realtime_messages') THEN
        ALTER PUBLICATION supabase_realtime ADD TABLE public.realtime_messages;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.cleanup_old_realtime_messages(integer)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.cleanup_old_realtime_messages(retention_days integer DEFAULT 7)
 RETURNS integer
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    deleted_count INTEGER;
BEGIN
    DELETE FROM public.realtime_messages 
    WHERE created_at < NOW() - INTERVAL '1 day' * retention_days;
    
    GET DIAGNOSTICS deleted_count = ROW_COUNT;
    
    RETURN deleted_count;
END;
$function$
$fn$;
        ALTER FUNCTION public.cleanup_old_realtime_messages(integer) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.cleanup_old_realtime_messages(integer) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.cleanup_old_realtime_messages(integer) TO postgres, service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.get_active_realtime_topics(integer)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.get_active_realtime_topics(since_minutes integer DEFAULT 60)
 RETURNS TABLE(topic text, message_count bigint, unique_users bigint, last_activity timestamp with time zone)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT 
        rm.topic,
        COUNT(*) as message_count,
        COUNT(DISTINCT rm.user_id) as unique_users,
        MAX(rm.created_at) as last_activity
    FROM public.realtime_messages rm
    WHERE rm.created_at >= NOW() - INTERVAL '1 minute' * since_minutes
    GROUP BY rm.topic
    ORDER BY last_activity DESC;
END;
$function$
$fn$;
        ALTER FUNCTION public.get_active_realtime_topics(integer) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.get_active_realtime_topics(integer) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.get_active_realtime_topics(integer) TO postgres, service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.get_user_accessible_topics()') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.get_user_accessible_topics()
 RETURNS TABLE(topic text)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RETURN QUERY
    SELECT DISTINCT rm.topic
    FROM public.realtime_messages rm
    WHERE rm.created_at >= NOW() - INTERVAL '1 day'
    ORDER BY rm.topic;
END;
$function$
$fn$;
        ALTER FUNCTION public.get_user_accessible_topics() OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.get_user_accessible_topics() FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.get_user_accessible_topics() TO postgres, service_role;
    END IF;
END
$mig$;

DO $mig$
BEGIN
    IF to_regprocedure('public.send_system_message(text,jsonb)') IS NULL THEN
        EXECUTE $fn$
CREATE OR REPLACE FUNCTION public.send_system_message(target_topic text, message_payload jsonb)
 RETURNS uuid
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    message_id UUID;
BEGIN
    INSERT INTO public.realtime_messages (
        topic,
        user_id,
        payload,
        message_type
    ) VALUES (
        target_topic,
        NULL, -- System messages have no user_id
        message_payload,
        'system'
    )
    RETURNING id INTO message_id;
    
    RETURN message_id;
END;
$function$
$fn$;
        ALTER FUNCTION public.send_system_message(text,jsonb) OWNER TO supabase_admin;
        REVOKE ALL ON FUNCTION public.send_system_message(text,jsonb) FROM PUBLIC, anon, authenticated;
        GRANT EXECUTE ON FUNCTION public.send_system_message(text,jsonb) TO postgres, service_role;
    END IF;
END
$mig$;
