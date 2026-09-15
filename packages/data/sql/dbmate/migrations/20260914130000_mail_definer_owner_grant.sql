-- migrate:up

-- RESTORE THE PRIVILEGE THE DEFINER FUNCTIONS ACTUALLY RUN ON
--
-- 20260914120000_mail_reads_auth_uid dropped `GRANT ALL ON mail.messages TO
-- service_role` on the grounds that nothing used it: the definer functions run
-- as postgres and do not consult the caller's grants. The first half is right
-- and the second half is wrong, because of how postgres is set up here:
--
--   postgres     rolsuper = false, and a MEMBER of service_role
--   mail.messages  owned by supabase_admin, no grant to postgres
--
-- postgres is not a superuser on this cluster. Its access to mail.messages was
-- inherited through that service_role membership -- so revoking service_role
-- took the privilege away from every SECURITY DEFINER function owned by
-- postgres at the same time. That is all of them:
--
--   stalwart_ingest            INSERT  -> inbound mail stopped being stored
--   herbmail_outbound_prepare  INSERT  -> sending stopped
--   herbmail_outbound_mark     UPDATE  -> results stopped being recorded
--   the six reads              SELECT
--   mail-messages-purge (cron) DELETE  -> retention stopped
--
-- The fix is to grant postgres what it needs directly, rather than leaving it
-- to arrive sideways through a role membership. service_role stays revoked --
-- that part was the point, and it still holds: membership runs from postgres
-- to service_role, not the other way, so granting postgres hands service_role
-- nothing.
--
-- WHY CI DID NOT CATCH IT: the dbmate CI job connects as supabase_admin, which
-- IS a superuser, while the prod runner connects as postgres. Privilege
-- regressions are invisible under a superuser. The companion test therefore
-- calls the functions rather than asserting on has_function_privilege, which
-- is what the previous migration's test did and why it passed.

GRANT SELECT, INSERT, UPDATE, DELETE ON mail.messages TO postgres;

COMMENT ON TABLE mail.messages IS
    'Single store for herbmail.com mail. via=smtp rows arrive from the Stalwart MTA hook; via=internal rows are user-to-user messages that never touch SMTP. Purged after 90 days by pg_cron. Reachable only through SECURITY DEFINER functions owned by postgres, which is why postgres is granted directly here -- it is not a superuser on this cluster and must not depend on its service_role membership for access.';

DO $$
BEGIN
    IF NOT has_table_privilege('postgres', 'mail.messages', 'INSERT') THEN
        RAISE EXCEPTION 'postgres must be able to insert into mail.messages';
    END IF;
    IF NOT has_table_privilege('postgres', 'mail.messages', 'UPDATE') THEN
        RAISE EXCEPTION 'postgres must be able to update mail.messages';
    END IF;
    IF NOT has_table_privilege('postgres', 'mail.messages', 'DELETE') THEN
        RAISE EXCEPTION 'postgres must be able to delete from mail.messages';
    END IF;
    -- The property the previous migration was after, still standing.
    IF has_table_privilege('service_role', 'mail.messages', 'SELECT') THEN
        RAISE EXCEPTION 'service_role must not hold a direct grant on mail.messages';
    END IF;
END;
$$;

-- migrate:down

REVOKE SELECT, INSERT, UPDATE, DELETE ON mail.messages FROM postgres;
