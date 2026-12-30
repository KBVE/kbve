-- migrate:up

-- Round 1 of docs/plans/sql-migration-audit: what any signed-in user or
-- anonymous visitor could reach on 2026-11-18.

-- discord.sh's proxy_* RPCs let any signed-in user submit or repoint a listing
-- and vote without kbve-ballot's invite and captcha checks. Nothing calls them;
-- every write goes through the service_* functions behind kbve-ballot.
DO $$
DECLARE
    f regprocedure;
BEGIN
    FOR f IN
        SELECT p.oid::regprocedure
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'discordsh'
          AND p.proname IN ('proxy_cast_vote', 'proxy_submit_server', 'proxy_update_server')
    LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
    END LOOP;
END
$$;

-- Ban reasons, report notes and moderator ids, readable by anyone over
-- PostgREST. Nothing reads the table through anon or authenticated; the forum
-- service reads it as the service role.
DO $$
BEGIN
    IF to_regclass('forum.moderation_actions') IS NOT NULL THEN
        REVOKE SELECT ON forum.moderation_actions FROM anon, authenticated;
    END IF;
END
$$;

-- Mailbox names a CA or a mail operator trusts: whoever held hostmaster@
-- could pass email validation for a certificate on herbmail.com. Anchored,
-- because the banlist matches by regex and these are ordinary words inside
-- longer names.
DO $$
BEGIN
    IF to_regclass('profile.username_banlist') IS NOT NULL THEN
        INSERT INTO profile.username_banlist (pattern, description, category)
        SELECT '^(abuse|hostmaster|postmaster|webmaster|security|noreply|no-reply|no_reply|mailer-daemon|mailerdaemon|root|ssladmin|admin-ssl|info|billing|privacy|legal)$',
               'Role mailboxes trusted by CAs and mail operators',
               'reserved'
        WHERE NOT EXISTS (
            SELECT 1 FROM profile.username_banlist
            WHERE description = 'Role mailboxes trusted by CAs and mail operators'
        );
    END IF;
END
$$;

-- migrate:down

-- The proxy grants and the moderation log reads are not put back: both were
-- the holes this migration closes.
DO $$
BEGIN
    IF to_regclass('profile.username_banlist') IS NOT NULL THEN
        DELETE FROM profile.username_banlist
        WHERE description = 'Role mailboxes trusted by CAs and mail operators';
    END IF;
END
$$;
