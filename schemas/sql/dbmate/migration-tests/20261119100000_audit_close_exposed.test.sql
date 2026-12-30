-- Companion test fixtures for 20261119100000_audit_close_exposed.
-- Run via: ./test-migration.sh 20261119100000_audit_close_exposed
--
-- After up, no signed-in user can call discordsh's proxy_* RPCs, nobody but
-- the service role reads forum.moderation_actions, and role mailbox names are
-- banned. After down, only the banlist row is removed: the grants were holes.

-- SEED

-- The banlist was made on prod outside these migrations; a stand-in with its
-- shape lets the replica prove the insert.
CREATE SCHEMA IF NOT EXISTS profile;
CREATE TABLE IF NOT EXISTS profile.username_banlist (
    id BIGSERIAL PRIMARY KEY,
    pattern TEXT NOT NULL,
    description TEXT,
    is_active BOOLEAN NOT NULL DEFAULT true,
    category TEXT NOT NULL DEFAULT 'reserved'
);

DO $$
DECLARE
    f regprocedure;
BEGIN
    FOR f IN
        SELECT p.oid::regprocedure FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'discordsh' AND p.proname LIKE 'proxy_%'
    LOOP
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO authenticated', f);
    END LOOP;
END
$$;
GRANT SELECT ON forum.moderation_actions TO anon, authenticated;

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'discordsh' AND p.proname LIKE 'proxy_%'
          AND (has_function_privilege('authenticated', p.oid, 'EXECUTE')
               OR has_function_privilege('anon', p.oid, 'EXECUTE'))
    ) THEN
        RAISE EXCEPTION 'fail: a discordsh proxy_* RPC is still callable by anon or authenticated';
    END IF;
    IF has_table_privilege('anon', 'forum.moderation_actions', 'SELECT')
       OR has_table_privilege('authenticated', 'forum.moderation_actions', 'SELECT') THEN
        RAISE EXCEPTION 'fail: forum.moderation_actions is still readable outside the service role';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM profile.username_banlist WHERE is_active AND 'hostmaster' ~ pattern) THEN
        RAISE EXCEPTION 'fail: hostmaster is not banned';
    END IF;
    IF EXISTS (SELECT 1 FROM profile.username_banlist b
               WHERE b.description = 'Role mailboxes trusted by CAs and mail operators'
                 AND ('rootbeer' ~ b.pattern OR 'infosec' ~ b.pattern)) THEN
        RAISE EXCEPTION 'fail: the role-mailbox pattern bans ordinary names';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM profile.username_banlist
               WHERE description = 'Role mailboxes trusted by CAs and mail operators') THEN
        RAISE EXCEPTION 'fail: down left the role-mailbox ban';
    END IF;
END
$$;
