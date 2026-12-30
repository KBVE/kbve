-- migrate:up

-- ============================================================
-- POSTGREST RELOADS ITSELF ON DDL
--
-- PostgREST caches the schema and only re-reads it on
-- NOTIFY pgrst, 'reload schema'. A migration that forgot the NOTIFY left new
-- functions answering PGRST202 until PostgREST was restarted by hand
-- (20261120010000_apikeys_schema_init, 2026-11-19). These are the event
-- triggers PostgREST's docs recommend: any DDL or drop notifies on commit,
-- so no migration has to remember and nothing has to be restarted.
--
-- NOTIFY is delivered at commit, so a migration that rolls back sends
-- nothing, and several DDL statements in one transaction reload once.
-- ============================================================

CREATE OR REPLACE FUNCTION public.pgrst_watch()
RETURNS event_trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    NOTIFY pgrst, 'reload schema';
END;
$$;

DROP EVENT TRIGGER IF EXISTS pgrst_ddl_watch;
CREATE EVENT TRIGGER pgrst_ddl_watch ON ddl_command_end
    EXECUTE PROCEDURE public.pgrst_watch();

DROP EVENT TRIGGER IF EXISTS pgrst_drop_watch;
CREATE EVENT TRIGGER pgrst_drop_watch ON sql_drop
    EXECUTE PROCEDURE public.pgrst_watch();

-- Owned by postgres, not the superuser: supautils skips an event trigger
-- whose function the superuser owns, so a run as supabase_admin (the local
-- test harness) would install a watch that never fires.
ALTER FUNCTION public.pgrst_watch() OWNER TO postgres;
REVOKE ALL ON FUNCTION public.pgrst_watch() FROM PUBLIC, anon, authenticated, service_role;

-- migrate:down

DROP EVENT TRIGGER IF EXISTS pgrst_drop_watch;
DROP EVENT TRIGGER IF EXISTS pgrst_ddl_watch;
DROP FUNCTION IF EXISTS public.pgrst_watch();
NOTIFY pgrst, 'reload schema';
