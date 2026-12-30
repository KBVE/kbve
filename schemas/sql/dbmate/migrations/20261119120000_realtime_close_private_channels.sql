-- migrate:up

-- Round 2 of docs/plans/sql-migration-audit.
--
-- realtime.messages is the table Realtime checks a private channel's reads
-- and writes against. Four policies made on prod outside these migrations let
-- anon and any signed-in user read and push on every private channel: one
-- named "service role has full access" that names anon and authenticated,
-- two insert policies with CHECK true or only an extension check, and a read
-- policy with USING true. Every client today uses public postgres_changes
-- channels, which never consult these policies, and the table is empty, so
-- closing them changes nothing that runs; it keeps the first private channel
-- from opening onto everyone. The narrow presence and demo policies stay.
--
-- The four realtime helpers in public run as supabase_admin with no
-- search_path. Their bodies already qualify every object, so pinning it to ''
-- changes no result. Only service_role can call them.

DO $$
BEGIN
    IF to_regclass('realtime.messages') IS NOT NULL THEN
        DROP POLICY IF EXISTS "service role has full access to broadcast messages" ON realtime.messages;
        DROP POLICY IF EXISTS "authenticated users can read broadcast messages" ON realtime.messages;
        DROP POLICY IF EXISTS "authenticated users can insert broadcast messagesAllow pushing " ON realtime.messages;
        DROP POLICY IF EXISTS "Allow pushing broadcasts for authenticated users only" ON realtime.messages;
        CREATE POLICY "service role has full access to broadcast messages" ON realtime.messages
            FOR ALL TO service_role USING (true) WITH CHECK (true);
    END IF;
END
$$;

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'public.cleanup_old_realtime_messages(integer)',
        'public.get_active_realtime_topics(integer)',
        'public.get_user_accessible_topics()',
        'public.send_system_message(text,jsonb)'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN
            EXECUTE format('ALTER FUNCTION %s SET search_path = %L', f, '');
        END IF;
    END LOOP;
END
$$;

-- migrate:down

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'public.cleanup_old_realtime_messages(integer)',
        'public.get_active_realtime_topics(integer)',
        'public.get_user_accessible_topics()',
        'public.send_system_message(text,jsonb)'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN
            EXECUTE format('ALTER FUNCTION %s RESET search_path', f);
        END IF;
    END LOOP;
END
$$;

-- The policies come back as prod had them, so a rollback is exact. They are
-- the hole this migration closes; prefer a new migration to rolling back.
DO $$
BEGIN
    IF to_regclass('realtime.messages') IS NOT NULL THEN
        DROP POLICY IF EXISTS "service role has full access to broadcast messages" ON realtime.messages;
        CREATE POLICY "service role has full access to broadcast messages" ON realtime.messages
            FOR ALL TO authenticated, anon, service_role USING (true) WITH CHECK (true);
        CREATE POLICY "authenticated users can read broadcast messages" ON realtime.messages
            FOR SELECT TO authenticated, anon USING (true);
        CREATE POLICY "authenticated users can insert broadcast messagesAllow pushing " ON realtime.messages
            FOR INSERT TO authenticated, anon WITH CHECK (true);
        CREATE POLICY "Allow pushing broadcasts for authenticated users only" ON realtime.messages
            FOR INSERT TO authenticated, anon WITH CHECK (extension = 'broadcast');
    END IF;
END
$$;
