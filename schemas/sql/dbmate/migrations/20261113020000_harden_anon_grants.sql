-- migrate:up

-- ============================================================
-- Closes what the anon key could reach that it never should have.
--
-- PostgREST serves public and discordsh to anon, and the anon key ships in
-- the web bundle, so anything PUBLIC or anon can execute is open to anyone.
--
-- - discordsh.service_load_profile went executable by PUBLIC when
--   20260409210000 dropped and recreated it: its REVOKE sat in the down
--   section, and a dropped function loses its grants. It returns a profile
--   by Discord id with its auth_user_id, linking the two accounts.
-- - The kilobase extension's tables, sequences, views and functions take
--   Supabase's default grants for supabase_admin in public: anon could
--   write, delete and truncate the refresh schedule and its log, and call
--   every function that works on them. Only the extension itself, running as
--   the bootstrap superuser, uses them. Its type I/O functions are left:
--   Postgres never checks them.
-- - The realtime helpers are SECURITY DEFINER and were executable by
--   anon, one of them a delete.
-- - Two realtime_messages policies let any signed-in user update or delete
--   every row, beside the per-owner ones that were meant to govern.
-- - tracker's SECURITY DEFINER functions are executable by PUBLIC. anon has
--   no USAGE on tracker today, so this is the second lock, not the first.
-- - public.user_search reads pg_shadow for the pooler. 20260515064554
--   revoked it from PUBLIC only; where the creator's default privileges
--   name anon, as they do for supabase_admin, anon kept it. Not restored
--   going down.
--
-- The realtime and tracker objects were made outside these migrations, so
-- each is changed only where it exists.
-- ============================================================

REVOKE ALL ON FUNCTION discordsh.service_load_profile(BIGINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION discordsh.service_load_profile(BIGINT) TO service_role;

REVOKE ALL ON FUNCTION public.user_search(TEXT) FROM PUBLIC, anon, authenticated;

DO $$
DECLARE
    r RECORD;
BEGIN
    FOR r IN
        SELECT c.oid::regclass AS rel, c.relkind
          FROM pg_depend d
          JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
          JOIN pg_class c ON c.oid = d.objid
         WHERE d.classid = 'pg_class'::regclass AND d.deptype = 'e'
           AND c.relkind IN ('r', 'S', 'v', 'm')
    LOOP
        IF r.relkind = 'S' THEN
            EXECUTE format('REVOKE ALL ON SEQUENCE %s FROM PUBLIC, anon, authenticated', r.rel);
        ELSE
            EXECUTE format('REVOKE ALL ON TABLE %s FROM PUBLIC, anon, authenticated', r.rel);
        END IF;
        IF r.relkind = 'r' THEN
            EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', r.rel);
        END IF;
    END LOOP;

    FOR r IN
        SELECT p.oid::regprocedure AS fn
          FROM pg_depend d
          JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
          JOIN pg_proc p ON p.oid = d.objid
         WHERE d.classid = 'pg_proc'::regclass AND d.deptype = 'e'
           AND NOT EXISTS (SELECT 1 FROM pg_type t
                            WHERE p.oid IN (t.typinput, t.typoutput, t.typreceive, t.typsend))
    LOOP
        EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', r.fn);
    END LOOP;
END;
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
            EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC, anon, authenticated', f);
        END IF;
    END LOOP;

    FOREACH f IN ARRAY ARRAY[
        'tracker.cleanup_stale_assignments(interval)',
        'tracker.get_user_provider_count(uuid)',
        'tracker.get_next_available_shard(text,integer,interval)',
        'tracker.upsert_instance_assignment(text,text,text,inet,text,text,text,text,integer)',
        'tracker.find_user_by_discord_id(text)',
        'tracker.find_user_by_provider(text,text)',
        'tracker.get_user_all_providers(uuid)',
        'tracker.check_provider_exists(text,text)',
        'tracker.find_users_by_email_pattern(text,integer)'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN
            EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC', f);
        END IF;
    END LOOP;

    IF to_regclass('public.realtime_messages') IS NOT NULL THEN
        DROP POLICY IF EXISTS "authenticated_users_update_messages" ON public.realtime_messages;
        DROP POLICY IF EXISTS "authenticated_users_delete_messages" ON public.realtime_messages;
    END IF;
END;
$$;

-- migrate:down

DO $$
DECLARE
    f TEXT;
BEGIN
    FOREACH f IN ARRAY ARRAY[
        'tracker.cleanup_stale_assignments(interval)',
        'tracker.get_user_provider_count(uuid)',
        'tracker.get_next_available_shard(text,integer,interval)',
        'tracker.upsert_instance_assignment(text,text,text,inet,text,text,text,text,integer)',
        'tracker.find_user_by_discord_id(text)',
        'tracker.find_user_by_provider(text,text)',
        'tracker.get_user_all_providers(uuid)',
        'tracker.check_provider_exists(text,text)',
        'tracker.find_users_by_email_pattern(text,integer)'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN
            EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO PUBLIC', f);
        END IF;
    END LOOP;

    FOREACH f IN ARRAY ARRAY[
        'public.cleanup_old_realtime_messages(integer)',
        'public.get_active_realtime_topics(integer)',
        'public.get_user_accessible_topics()',
        'public.send_system_message(text,jsonb)'
    ] LOOP
        IF to_regprocedure(f) IS NOT NULL THEN
            EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO PUBLIC, anon, authenticated', f);
        END IF;
    END LOOP;

    IF to_regclass('public.realtime_messages') IS NOT NULL THEN
        CREATE POLICY "authenticated_users_update_messages" ON public.realtime_messages
            FOR UPDATE TO authenticated USING (true) WITH CHECK (true);
        CREATE POLICY "authenticated_users_delete_messages" ON public.realtime_messages
            FOR DELETE TO authenticated USING (true);
    END IF;
END;
$$;

DO $$
DECLARE
    r RECORD;
BEGIN
    FOR r IN
        SELECT c.oid::regclass AS rel, c.relkind
          FROM pg_depend d
          JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
          JOIN pg_class c ON c.oid = d.objid
         WHERE d.classid = 'pg_class'::regclass AND d.deptype = 'e'
           AND c.relkind IN ('r', 'S', 'v', 'm')
    LOOP
        IF r.relkind = 'S' THEN
            EXECUTE format('GRANT ALL ON SEQUENCE %s TO anon, authenticated', r.rel);
        ELSE
            EXECUTE format('GRANT ALL ON TABLE %s TO anon, authenticated', r.rel);
        END IF;
        IF r.relkind = 'r' THEN
            EXECUTE format('ALTER TABLE %s DISABLE ROW LEVEL SECURITY', r.rel);
        END IF;
    END LOOP;

    FOR r IN
        SELECT p.oid::regprocedure AS fn, p.proname
          FROM pg_depend d
          JOIN pg_extension e ON e.oid = d.refobjid AND e.extname = 'kilobase'
          JOIN pg_proc p ON p.oid = d.objid
         WHERE d.classid = 'pg_proc'::regclass AND d.deptype = 'e'
           AND NOT EXISTS (SELECT 1 FROM pg_type t
                            WHERE p.oid IN (t.typinput, t.typoutput, t.typreceive, t.typsend))
    LOOP
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO anon, authenticated', r.fn);
        IF r.proname <> 'kilobase_try_refresh' THEN
            EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO PUBLIC', r.fn);
        END IF;
    END LOOP;
END;
$$;

GRANT EXECUTE ON FUNCTION discordsh.service_load_profile(BIGINT) TO PUBLIC;
