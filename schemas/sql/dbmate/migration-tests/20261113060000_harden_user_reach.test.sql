-- Companion test fixtures for 20261113060000_harden_user_reach.
-- Run via: ./test-migration.sh 20261113060000_harden_user_reach
--
-- After up, a signed-in user cannot ask who blocked whom, resolve a username
-- to an id, or test staff status over RPC, yet the friendships policy still
-- hides a blocked pair; realtime, pg_net, pg_durable and GraphQL are closed
-- to anon and authenticated; the inventory, gh and wallet firecracker tables
-- have RLS with store_api_owner keeping its reads. Down puts each back.

-- SEED

INSERT INTO auth.users (id) VALUES
    ('e1000000-0000-4000-8000-000000000001'),
    ('e1000000-0000-4000-8000-000000000002')
ON CONFLICT (id) DO NOTHING;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_t TEXT;
BEGIN
    IF has_function_privilege('authenticated', 'profile.is_blocked_by(uuid,uuid)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'profile.user_id_for_username(text)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'forum.is_staff(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: an oracle is still callable by a signed-in user';
    END IF;
    IF NOT has_function_privilege('service_role', 'profile.is_blocked_by(uuid,uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role lost profile.is_blocked_by';
    END IF;
    IF NOT has_function_privilege('authenticated', 'profile_rls.is_blocked_by(uuid,uuid)', 'EXECUTE')
       OR has_function_privilege('anon', 'profile_rls.is_blocked_by(uuid,uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: the policy helper has the wrong grants';
    END IF;
    IF (SELECT pg_get_expr(polqual, polrelid) FROM pg_policy
         WHERE polname = 'friendships_participant_read') NOT LIKE '%profile_rls.is_blocked_by%' THEN
        RAISE EXCEPTION 'fail: the friendships policy does not use the profile_rls helper';
    END IF;

    IF EXISTS (SELECT 1 FROM pg_policies WHERE tablename = 'realtime_messages'
                AND cmd = 'SELECT' AND qual = 'true') THEN
        RAISE EXCEPTION 'fail: every signed-in user still reads every realtime message';
    END IF;
    IF has_table_privilege('anon', 'public.realtime_messages', 'SELECT')
       OR has_table_privilege('authenticated', 'public.realtime_messages', 'TRUNCATE') THEN
        RAISE EXCEPTION 'fail: realtime_messages still open past RLS';
    END IF;

    IF has_function_privilege('anon', 'net.http_post(text,jsonb,jsonb,jsonb,integer)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'net.http_get(text,jsonb,jsonb,integer)', 'EXECUTE')
       OR has_table_privilege('public', 'net.http_request_queue', 'INSERT')
       OR has_schema_privilege('anon', 'net', 'USAGE') THEN
        RAISE EXCEPTION 'fail: pg_net still reachable';
    END IF;

    IF has_schema_privilege('anon', '_duroxide', 'USAGE')
       OR EXISTS (SELECT 1 FROM pg_proc p WHERE p.pronamespace = '_duroxide'::regnamespace
                   AND has_function_privilege('authenticated', p.oid, 'EXECUTE')) THEN
        RAISE EXCEPTION 'fail: _duroxide still reachable';
    END IF;

    IF has_function_privilege('anon', 'graphql_public.graphql(text,text,jsonb,jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: graphql still open to anon';
    END IF;

    IF to_regclass('supabase_functions.hooks') IS NOT NULL
       AND has_table_privilege('anon', 'supabase_functions.hooks', 'INSERT') THEN
        RAISE EXCEPTION 'fail: supabase_functions.hooks still writable by anon';
    END IF;

    FOREACH v_t IN ARRAY ARRAY['gh.comment_mirror', 'gh.issue', 'gh.issue_event', 'gh.requeue_audit',
                               'wallet.firecracker_hold', 'wallet.firecracker_deployment',
                               'inventory.item', 'inventory.bridge_request', 'inventory.bridge_receipt',
                               'inventory.bridge_secret', 'inventory.account_security', 'inventory.transition'] LOOP
        IF NOT (SELECT relrowsecurity FROM pg_class WHERE oid = v_t::regclass) THEN
            RAISE EXCEPTION 'fail: RLS off on %', v_t;
        END IF;
    END LOOP;
    IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'inventory' AND tablename = 'item'
                    AND policyname = 'store_api_owner_reads') THEN
        RAISE EXCEPTION 'fail: store_api_owner lost its read of inventory.item';
    END IF;
END;
$$;

-- A blocked pair stays hidden through the moved helper, an unblocked one shows.
DO $$
DECLARE
    v_seen INTEGER;
BEGIN
    DELETE FROM profile.blocks WHERE blocker_id IN ('e1000000-0000-4000-8000-000000000001', 'e1000000-0000-4000-8000-000000000002');
    DELETE FROM profile.friendships WHERE low_user_id = 'e1000000-0000-4000-8000-000000000001';
    INSERT INTO profile.friendships (low_user_id, high_user_id, requested_by)
    VALUES ('e1000000-0000-4000-8000-000000000001', 'e1000000-0000-4000-8000-000000000002',
            'e1000000-0000-4000-8000-000000000001');

    PERFORM set_config('request.jwt.claims', '{"sub":"e1000000-0000-4000-8000-000000000001","role":"authenticated"}', true);
    SET LOCAL ROLE authenticated;
    SELECT count(*) INTO v_seen FROM profile.friendships WHERE high_user_id = 'e1000000-0000-4000-8000-000000000002';
    RESET ROLE;
    IF v_seen <> 1 THEN
        RAISE EXCEPTION 'fail: an unblocked friendship is hidden (%)', v_seen;
    END IF;

    INSERT INTO profile.blocks (blocker_id, blocked_id)
    VALUES ('e1000000-0000-4000-8000-000000000002', 'e1000000-0000-4000-8000-000000000001');
    SET LOCAL ROLE authenticated;
    SELECT count(*) INTO v_seen FROM profile.friendships WHERE high_user_id = 'e1000000-0000-4000-8000-000000000002';
    RESET ROLE;
    IF v_seen <> 0 THEN
        RAISE EXCEPTION 'fail: a blocked friendship shows (%)', v_seen;
    END IF;

    DELETE FROM profile.blocks WHERE blocker_id = 'e1000000-0000-4000-8000-000000000002';
    DELETE FROM profile.friendships WHERE low_user_id = 'e1000000-0000-4000-8000-000000000001';
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regnamespace('profile_rls') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: down left profile_rls';
    END IF;
    IF NOT has_function_privilege('authenticated', 'profile.is_blocked_by(uuid,uuid)', 'EXECUTE')
       OR NOT has_function_privilege('authenticated', 'forum.is_staff(uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore the profile and forum grants';
    END IF;
    IF NOT has_function_privilege('anon', 'net.http_post(text,jsonb,jsonb,jsonb,integer)', 'EXECUTE')
       OR NOT has_table_privilege('public', 'net.http_request_queue', 'INSERT') THEN
        RAISE EXCEPTION 'fail: down did not restore pg_net';
    END IF;
    IF NOT has_function_privilege('anon', 'graphql_public.graphql(text,text,jsonb,jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: down did not restore graphql';
    END IF;
    IF (SELECT relrowsecurity FROM pg_class WHERE oid = 'inventory.item'::regclass) THEN
        RAISE EXCEPTION 'fail: down left RLS on inventory.item';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE tablename = 'realtime_messages'
                    AND policyname = 'authenticated_users_read_messages') THEN
        RAISE EXCEPTION 'fail: down did not restore the realtime read policy';
    END IF;
END;
$$;
