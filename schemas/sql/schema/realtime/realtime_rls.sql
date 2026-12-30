-- realtime.messages: the policy Realtime checks private channels against.
--
-- The Realtime service creates the table, so where it has never run there is
-- nothing to do. Its own grants on the table and schema are not repeated here.
-- Production also carries Studio-made policies no migration creates: "Allow
-- Anon Presence", "Allow listening for broadcasts from a specific channel"
-- (topic 'demo') and "Service Role All". A feature that adds a private channel
-- adds a policy scoped to its own topics.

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
