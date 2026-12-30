-- Companion test fixtures for 20261218204844_discordsh_service_only_reads.
-- Run via: ./test-migration.sh 20261218204844_discordsh_service_only_reads
--
-- After up: no client role reaches any table, column or function in discordsh,
-- and the service functions still read it. After down: the four public reads.

-- SEED

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_found TEXT;
BEGIN
    SELECT string_agg(r.role || ' ' || c.relname, ', ') INTO v_found
      FROM pg_class c CROSS JOIN (VALUES ('anon'), ('authenticated')) r(role)
     WHERE c.relnamespace = 'discordsh'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm')
       AND (has_any_column_privilege(r.role, c.oid, 'SELECT, INSERT, UPDATE, REFERENCES')
            OR has_table_privilege(r.role, c.oid, 'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER'));
    IF v_found IS NOT NULL THEN RAISE EXCEPTION 'fail: client roles reach %', v_found; END IF;

    SELECT string_agg(r.role || ' ' || p.proname, ', ') INTO v_found
      FROM pg_proc p CROSS JOIN (VALUES ('anon'), ('authenticated')) r(role)
     WHERE p.pronamespace = 'discordsh'::regnamespace
       AND has_function_privilege(r.role, p.oid, 'EXECUTE');
    IF v_found IS NOT NULL THEN RAISE EXCEPTION 'fail: client roles call %', v_found; END IF;

    IF has_schema_privilege('anon', 'discordsh', 'USAGE')
       OR has_schema_privilege('authenticated', 'discordsh', 'USAGE') THEN
        RAISE EXCEPTION 'fail: client roles still use the schema';
    END IF;
    SELECT string_agg(policyname || ' on ' || tablename, ', ') INTO v_found
      FROM pg_policies WHERE schemaname = 'discordsh' AND roles <> '{service_role}';
    IF v_found IS NOT NULL THEN RAISE EXCEPTION 'fail: a client policy is left: %', v_found; END IF;
END;
$$;

SET ROLE service_role;
SELECT count(*) FROM discordsh.service_list_listings();
SELECT count(*) FROM public.proxy_list_servers();
RESET ROLE;

-- ASSERT_AFTER_DOWN

SET ROLE anon;
SELECT listing_id, language, featured_until FROM discordsh.listings LIMIT 1;
SELECT server_id, invite_code FROM discordsh.servers LIMIT 1;
SELECT bot_id FROM discordsh.bots LIMIT 1;
SELECT votes FROM discordsh.listing_vote_months LIMIT 1;
RESET ROLE;

DO $$
BEGIN
    IF has_column_privilege('anon', 'discordsh.listings', 'owner_id', 'SELECT') THEN
        RAISE EXCEPTION 'fail: down opened owner_id to anon';
    END IF;
END;
$$;
