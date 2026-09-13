-- Companion test fixtures for 20260913070000_profile_friendships.
-- Run via: ./test-migration.sh 20260913070000_profile_friendships

-- SEED

INSERT INTO auth.users (id)
VALUES
    ('c0000000-0000-4000-8000-000000000001'),
    ('c0000000-0000-4000-8000-000000000002'),
    ('c0000000-0000-4000-8000-000000000003')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES
    ('c0000000-0000-4000-8000-000000000001', 'friendtest-amy'),
    ('c0000000-0000-4000-8000-000000000002', 'friendtest-ben'),
    ('c0000000-0000-4000-8000-000000000003', 'friendtest-cal')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    amy constant uuid := 'c0000000-0000-4000-8000-000000000001';
    ben constant uuid := 'c0000000-0000-4000-8000-000000000002';
    cal constant uuid := 'c0000000-0000-4000-8000-000000000003';
    r   jsonb;
    n   integer;
BEGIN
    -- The pair ordering is the table's identity, not a caller convention.
    BEGIN
        INSERT INTO profile.friendships (low_user_id, high_user_id, requested_by)
        VALUES (greatest(amy, ben), least(amy, ben), amy);
        RAISE EXCEPTION 'fail: unordered pair accepted';
    EXCEPTION WHEN check_violation THEN NULL;
    END;

    -- A request must come from one of the two parties.
    BEGIN
        INSERT INTO profile.friendships (low_user_id, high_user_id, requested_by)
        VALUES (least(amy, ben), greatest(amy, ben), cal);
        RAISE EXCEPTION 'fail: third party recorded as requester';
    EXCEPTION WHEN check_violation THEN NULL;
    END;

    r := profile.service_friend_request(amy, amy);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: self friendship accepted';
    END IF;

    -- Pending is not consent.
    r := profile.service_friend_request(amy, ben);
    IF r ->> 'state' <> 'pending' THEN
        RAISE EXCEPTION 'fail: first request gave %', r;
    END IF;
    IF profile.may_contact(amy, ben) THEN
        RAISE EXCEPTION 'fail: pending request already grants contact';
    END IF;

    -- You cannot answer your own request.
    r := profile.service_friend_respond(amy, ben, true);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: requester accepted their own request';
    END IF;
    IF profile.may_contact(amy, ben) THEN
        RAISE EXCEPTION 'fail: self-accept granted contact';
    END IF;

    r := profile.service_friend_respond(ben, amy, true);
    IF r ->> 'state' <> 'accepted' THEN
        RAISE EXCEPTION 'fail: accept gave %', r;
    END IF;
    IF NOT profile.may_contact(amy, ben) THEN
        RAISE EXCEPTION 'fail: accepted friendship does not grant contact';
    END IF;
    -- Symmetric: one row answers both directions.
    IF NOT profile.may_contact(ben, amy) THEN
        RAISE EXCEPTION 'fail: contact is not symmetric';
    END IF;

    SELECT count(*) INTO n FROM profile.friendships
     WHERE low_user_id = least(amy, ben) AND high_user_id = greatest(amy, ben);
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: % rows for one pair, expected exactly 1', n;
    END IF;

    -- Both sides asking is already mutual consent.
    PERFORM profile.service_friend_request(ben, cal);
    r := profile.service_friend_request(cal, ben);
    IF r ->> 'state' <> 'accepted' THEN
        RAISE EXCEPTION 'fail: mutual requests did not auto-accept, got %', r;
    END IF;

    -- A block outranks the friendship and ends it, so unblocking does not
    -- silently restore contact nobody re-consented to.
    PERFORM profile.service_block(ben, amy);
    IF profile.may_contact(amy, ben) THEN
        RAISE EXCEPTION 'fail: block did not revoke contact';
    END IF;
    SELECT count(*) INTO n FROM profile.friendships
     WHERE low_user_id = least(amy, ben) AND high_user_id = greatest(amy, ben);
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: friendship survived the block';
    END IF;

    PERFORM profile.service_unblock(ben, amy);
    IF profile.may_contact(amy, ben) THEN
        RAISE EXCEPTION 'fail: unblock silently restored the friendship';
    END IF;

    -- A blocked requester must not be able to tell they were blocked, and
    -- must not be able to fill the blocker's list with pending rows.
    PERFORM profile.service_block(cal, amy);
    r := profile.service_friend_request(amy, cal);
    IF (r ->> 'ok')::boolean IS NOT TRUE OR r ->> 'state' <> 'pending' THEN
        RAISE EXCEPTION 'fail: blocked request answered differently: %', r;
    END IF;
    SELECT count(*) INTO n FROM profile.friendships
     WHERE low_user_id = least(amy, cal) AND high_user_id = greatest(amy, cal);
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: blocked request wrote a row';
    END IF;

    -- ACL: service_* answer for any user id, so authenticated must not reach
    -- them; anon must reach nothing at all.
    IF has_function_privilege('authenticated',
        'profile.service_friend_request(uuid, uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated can call service_friend_request';
    END IF;
    IF has_function_privilege('authenticated',
        'profile.may_contact(uuid, uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated can probe may_contact';
    END IF;
    IF has_function_privilege('anon',
        'profile.proxy_friend_request(text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: anon can call proxy_friend_request';
    END IF;
    IF NOT has_function_privilege('authenticated',
        'profile.proxy_friend_request(text)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated lost proxy_friend_request';
    END IF;
    IF NOT has_function_privilege('service_role',
        'profile.may_contact(uuid, uuid)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role lost may_contact';
    END IF;

    -- RLS is the boundary here, since profile is PostgREST-exposed.
    SELECT count(*) INTO n FROM pg_tables
     WHERE schemaname = 'profile'
       AND tablename IN ('friendships', 'blocks')
       AND rowsecurity;
    IF n <> 2 THEN
        RAISE EXCEPTION 'fail: RLS not enabled on both tables, got %', n;
    END IF;
    -- Clients get SELECT and nothing else. A direct INSERT would sidestep the
    -- pair ordering, the block rules and the rate limit all at once, so the
    -- grant is the thing standing in the way and it gets asserted directly.
    IF has_table_privilege('authenticated', 'profile.friendships', 'INSERT')
       OR has_table_privilege('authenticated', 'profile.friendships', 'UPDATE')
       OR has_table_privilege('authenticated', 'profile.friendships', 'DELETE') THEN
        RAISE EXCEPTION 'fail: authenticated can write friendships directly';
    END IF;
    IF has_table_privilege('authenticated', 'profile.blocks', 'INSERT')
       OR has_table_privilege('authenticated', 'profile.blocks', 'UPDATE')
       OR has_table_privilege('authenticated', 'profile.blocks', 'DELETE') THEN
        RAISE EXCEPTION 'fail: authenticated can write blocks directly';
    END IF;
    IF has_table_privilege('anon', 'profile.friendships', 'SELECT') THEN
        RAISE EXCEPTION 'fail: anon can read friendships';
    END IF;
    IF has_table_privilege('anon', 'profile.blocks', 'SELECT') THEN
        RAISE EXCEPTION 'fail: anon can read blocks';
    END IF;
    IF NOT has_table_privilege('authenticated', 'profile.friendships', 'SELECT') THEN
        RAISE EXCEPTION 'fail: authenticated lost SELECT, RLS policies are dead code';
    END IF;

    -- No write policy exists either, so a future grant alone does not open
    -- the tables up.
    SELECT count(*) INTO n FROM pg_policies
     WHERE schemaname = 'profile'
       AND tablename IN ('friendships', 'blocks')
       AND cmd <> 'SELECT';
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: % write policies expose the tables directly', n;
    END IF;

    -- The blocked party must not learn of the block from the list either.
    r := profile.service_friend_list(amy);
    IF r::text LIKE '%friendtest-cal%' THEN
        RAISE EXCEPTION 'fail: blocked peer visible in list: %', r;
    END IF;

    PERFORM profile.service_unblock(cal, amy);
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    n integer;
BEGIN
    SELECT count(*) INTO n FROM pg_tables
     WHERE schemaname = 'profile' AND tablename IN ('friendships', 'blocks');
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: % tables survived rollback', n;
    END IF;

    SELECT count(*) INTO n
      FROM pg_proc p JOIN pg_namespace ns ON ns.oid = p.pronamespace
     WHERE ns.nspname = 'profile' AND p.proname LIKE '%friend%';
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: % friend functions survived rollback', n;
    END IF;
END $$;
