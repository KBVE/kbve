-- Companion test fixtures for 20260914120000_mail_reads_auth_uid.
-- Run via: ./test-migration.sh 20260914120000_mail_reads_auth_uid
--
-- The claim under test is narrow and worth stating: after this migration a
-- caller cannot read a mailbox it does not own, and holding the service_role
-- key does not help, because the wrappers take no owner parameter and a
-- service_role JWT carries no `sub` for auth.uid() to return.

-- SEED

-- The kilobase image ships an auth.uid() stub that reads only the legacy
-- `request.jwt.claim.sub` GUC. Prod runs PGRST_DB_USE_LEGACY_GUCS=false, so
-- PostgREST sets `request.jwt.claims` and the real Supabase auth.uid() reads
-- both. Patch the local one to match prod, exactly as
-- 20260516015242_wallet_marketplace_proxies.test.sql does; idempotent, and a
-- no-op anywhere the real function is already installed.
GRANT USAGE ON SCHEMA auth TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION auth.uid() TO anon, authenticated, service_role;
CREATE OR REPLACE FUNCTION auth.uid()
RETURNS UUID
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT NULLIF(
        COALESCE(
            current_setting('request.jwt.claim.sub', true),
            (NULLIF(current_setting('request.jwt.claims', true), '')::jsonb)->>'sub'
        ),
        ''
    )::UUID;
$$;

DELETE FROM mail.messages
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000041',
                   'b0000000-0000-4000-8000-000000000042');

INSERT INTO auth.users (id)
VALUES
    ('b0000000-0000-4000-8000-000000000041'),
    ('b0000000-0000-4000-8000-000000000042')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES
    ('b0000000-0000-4000-8000-000000000041', 'uidtest-ivy'),
    ('b0000000-0000-4000-8000-000000000042', 'uidtest-jon')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, message_id, received_at)
VALUES
    ('e0000000-0000-4000-8000-000000000001',
     'b0000000-0000-4000-8000-000000000041', 'smtp', 'in', 'friend@example.com', 'ivy@herbmail.com',
     'ivys mail', 'hers', '<i1@example.com>', now() - interval '2 hours'),

    ('e0000000-0000-4000-8000-000000000002',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'friend@example.com', 'jon@herbmail.com',
     'jons mail', 'his', '<j1@example.com>', now() - interval '2 hours');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    ivy      constant uuid := 'b0000000-0000-4000-8000-000000000041';
    jon      constant uuid := 'b0000000-0000-4000-8000-000000000042';
    ivy_msg  constant uuid := 'e0000000-0000-4000-8000-000000000001';
    r        jsonb;
BEGIN
    -- 1. The parameterised reads are gone from the schema PostgREST serves.
    --    Not merely revoked: absent, so no grant mistake can bring them back.
    IF EXISTS (
        SELECT 1 FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'public'
           AND p.proname IN ('herbmail_inbox_list', 'herbmail_message_get',
                             'herbmail_mailbox_stats', 'herbmail_thread_list',
                             'herbmail_thread_get', 'herbmail_friend_list')
           AND pg_get_function_identity_arguments(p.oid) LIKE '%p_user_id%'
    ) THEN
        RAISE EXCEPTION 'fail: a p_user_id read survives in public';
    END IF;

    -- 2. The implementations moved, they were not recreated: the bodies six
    --    migrations arrived at must still be there to call.
    IF NOT EXISTS (
        SELECT 1 FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'mail' AND p.proname = 'inbox_list'
    ) THEN
        RAISE EXCEPTION 'fail: mail.inbox_list missing';
    END IF;

    -- 3. Ivy, authenticated, sees her mail and only her mail.
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', ivy, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';

    r := public.herbmail_inbox_list();
    IF jsonb_array_length(r) <> 1 OR r -> 0 ->> 'subject' <> 'ivys mail' THEN
        RAISE EXCEPTION 'fail: ivy should see exactly her row, got %', r;
    END IF;

    r := public.herbmail_mailbox_stats();
    IF r ->> 'username' <> 'uidtest-ivy' THEN
        RAISE EXCEPTION 'fail: stats should be ivys, got %', r;
    END IF;

    r := public.herbmail_message_get(ivy_msg);
    IF r ->> 'subject' <> 'ivys mail' THEN
        RAISE EXCEPTION 'fail: ivy should read her own message, got %', r;
    END IF;

    -- 4. Jon cannot reach Ivy's message by id. This is the cross-user read the
    --    old p_user_id signature could not prevent on its own.
    PERFORM set_config('request.jwt.claims',
                       json_build_object('sub', jon, 'role', 'authenticated')::text, true);
    r := public.herbmail_message_get(ivy_msg);
    IF r IS NOT NULL THEN
        RAISE EXCEPTION 'fail: jon read ivys message, got %', r;
    END IF;

    r := public.herbmail_inbox_list();
    IF jsonb_array_length(r) <> 1 OR r -> 0 ->> 'subject' <> 'jons mail' THEN
        RAISE EXCEPTION 'fail: jon should see exactly his row, got %', r;
    END IF;

    EXECUTE 'RESET ROLE';
END;
$$;

DO $$
DECLARE
    ivy constant uuid := 'b0000000-0000-4000-8000-000000000041';
    r   jsonb;
BEGIN
    -- 5. No identity at all raises, rather than reading as NULL and returning
    --    an empty success. 28000 is what PostgREST turns into a 401.
    PERFORM set_config('request.jwt.claims', '', true);
    PERFORM set_config('request.jwt.claim.sub', '', true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    BEGIN
        r := public.herbmail_inbox_list();
        RAISE EXCEPTION 'fail: a call with no jwt claims should have raised, got %', r;
    EXCEPTION WHEN invalid_authorization_specification THEN
        NULL;
    END;
    EXECUTE 'RESET ROLE';

    -- 6. service_role cannot execute the wrappers. The shared key held by ~14
    --    workloads stops being a key to every mailbox.
    IF has_function_privilege('service_role',
            'public.herbmail_inbox_list(integer, timestamptz, uuid, text)', 'EXECUTE')
       OR has_function_privilege('service_role',
            'public.herbmail_message_get(uuid)', 'EXECUTE')
       OR has_function_privilege('service_role',
            'public.herbmail_thread_get(uuid, integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role can still execute a mail read';
    END IF;

    -- 7. Nor the moved implementations, which still take an owner parameter.
    IF has_function_privilege('service_role',
            'mail.inbox_list(uuid, integer, timestamptz, uuid, text)', 'EXECUTE')
       OR has_function_privilege('authenticated',
            'mail.inbox_list(uuid, integer, timestamptz, uuid, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a PostgREST role can execute mail.inbox_list';
    END IF;

    -- 8. And the table grant that would matter if `mail` were ever exposed.
    IF has_table_privilege('service_role', 'mail.messages', 'SELECT') THEN
        RAISE EXCEPTION 'fail: service_role retains SELECT on mail.messages';
    END IF;

    -- 9. Send and ingest are deliberately untouched: they have no user session
    --    to derive an identity from, so they keep service_role.
    IF NOT has_function_privilege('service_role',
            'public.herbmail_outbound_prepare(uuid, text, text, text, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: send path lost its grant';
    END IF;
    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: ingest lost its grant';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    ivy constant uuid := 'b0000000-0000-4000-8000-000000000041';
    r   jsonb;
BEGIN
    -- The parameterised reads come back under their public names, executable by
    -- service_role, and still carrying the bodies they had before the move.
    r := public.herbmail_inbox_list(ivy);
    IF jsonb_array_length(r) <> 1 OR r -> 0 ->> 'subject' <> 'ivys mail' THEN
        RAISE EXCEPTION 'fail: rollback should restore the p_user_id read, got %', r;
    END IF;

    IF NOT has_function_privilege('service_role',
            'public.herbmail_inbox_list(uuid, integer, timestamptz, uuid, text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: rollback should restore the service_role grant';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'mail' AND p.proname = 'inbox_list'
    ) THEN
        RAISE EXCEPTION 'fail: rollback left mail.inbox_list behind';
    END IF;
END;
$$;
