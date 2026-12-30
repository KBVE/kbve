-- Companion test fixtures for 20261120020000_pgrst_reload_on_ddl.
-- The claim: after up, DDL fires the watch triggers; after down, they are gone.

-- SEED

SELECT 1;

-- ASSERT_AFTER_UP

DO $$
BEGIN
    IF (SELECT count(*) FROM pg_event_trigger
         WHERE evtname IN ('pgrst_ddl_watch', 'pgrst_drop_watch') AND evtenabled <> 'D') <> 2 THEN
        RAISE EXCEPTION 'fail: both pgrst watch triggers should be enabled';
    END IF;
    IF (SELECT proowner::regrole::text FROM pg_proc WHERE oid = 'public.pgrst_watch()'::regprocedure) <> 'postgres' THEN
        RAISE EXCEPTION 'fail: pgrst_watch must be owned by postgres or supautils skips it';
    END IF;
    IF has_function_privilege('anon', 'public.pgrst_watch()', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: anon can execute pgrst_watch';
    END IF;
END
$$;

-- DDL still works with the triggers in place, including a drop.
CREATE TABLE public.pgrst_watch_probe (id int);
DROP TABLE public.pgrst_watch_probe;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_event_trigger WHERE evtname IN ('pgrst_ddl_watch', 'pgrst_drop_watch')) THEN
        RAISE EXCEPTION 'fail: pgrst watch triggers survived rollback';
    END IF;
END
$$;
