-- Companion test fixtures for 20260913080000_mail_send_to_friends.
-- Run via: ./test-migration.sh 20260913080000_mail_send_to_friends

-- SEED

INSERT INTO auth.users (id)
VALUES
    ('a1000000-0000-4000-8000-000000000001'),
    ('a1000000-0000-4000-8000-000000000002'),
    ('a1000000-0000-4000-8000-000000000003')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES
    ('a1000000-0000-4000-8000-000000000001', 'sendtest-ada'),
    ('a1000000-0000-4000-8000-000000000002', 'sendtest-bo'),
    ('a1000000-0000-4000-8000-000000000003', 'sendtest-cy')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

DELETE FROM mail.messages WHERE user_id IN (
    'a1000000-0000-4000-8000-000000000001',
    'a1000000-0000-4000-8000-000000000002',
    'a1000000-0000-4000-8000-000000000003');
DELETE FROM profile.friendships WHERE low_user_id IN (
    'a1000000-0000-4000-8000-000000000001',
    'a1000000-0000-4000-8000-000000000002',
    'a1000000-0000-4000-8000-000000000003');
DELETE FROM profile.blocks WHERE blocker_id IN (
    'a1000000-0000-4000-8000-000000000001',
    'a1000000-0000-4000-8000-000000000002',
    'a1000000-0000-4000-8000-000000000003');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    ada constant uuid := 'a1000000-0000-4000-8000-000000000001';
    bo  constant uuid := 'a1000000-0000-4000-8000-000000000002';
    cy  constant uuid := 'a1000000-0000-4000-8000-000000000003';
    r   jsonb;
BEGIN
    -- No prior mail and no friendship: still refused.
    r := public.herbmail_outbound_prepare(ada, 'sendtest-bo@herbmail.com', 'hi', 'body', NULL);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: cold send to a stranger was allowed';
    END IF;

    -- A pending request is not consent.
    PERFORM profile.service_friend_request(ada, bo);
    r := public.herbmail_outbound_prepare(ada, 'sendtest-bo@herbmail.com', 'hi', 'body', NULL);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: pending request allowed a send';
    END IF;

    -- Accepted: the conversation can start, in both directions.
    PERFORM profile.service_friend_respond(bo, ada, true);
    r := public.herbmail_outbound_prepare(ada, 'sendtest-bo@herbmail.com', 'hi', 'body', NULL);
    IF NOT (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: accepted friend could not be written to: %', r;
    END IF;
    r := public.herbmail_outbound_prepare(bo, 'sendtest-ada@herbmail.com', 'hi', 'body', NULL);
    IF NOT (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: friendship is not symmetric for sending: %', r;
    END IF;

    -- A block revokes it immediately.
    PERFORM profile.service_block(bo, ada);
    r := public.herbmail_outbound_prepare(ada, 'sendtest-bo@herbmail.com', 'hi', 'body', NULL);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: blocked sender could still write';
    END IF;
    PERFORM profile.service_unblock(bo, ada);

    -- External addresses are untouched: reply-only, friendship or not.
    PERFORM profile.service_friend_request(ada, cy);
    PERFORM profile.service_friend_respond(cy, ada, true);
    r := public.herbmail_outbound_prepare(ada, 'stranger@gmail.com', 'hi', 'body', NULL);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: cold send to an external address was allowed';
    END IF;

    -- The '@' split trap: this must not be read as a local address.
    r := public.herbmail_outbound_prepare(
        ada, 'sendtest-bo@herbmail.com@evil.example', 'hi', 'body', NULL);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: spoofed local-looking address was allowed';
    END IF;

    -- Replying to someone who wrote first still works with no friendship.
    INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, message_id, received_at)
    VALUES (ada, 'smtp', 'in', 'writer@gmail.com', 'sendtest-ada@herbmail.com',
            'hello', 'first', '<w1@gmail.com>', now() - interval '1 hour');
    r := public.herbmail_outbound_prepare(ada, 'writer@gmail.com', 'Re: hello', 'body', NULL);
    IF NOT (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: reply to a prior sender was refused: %', r;
    END IF;
END $$;

-- The wrappers herbmail-api actually calls.
DO $$
DECLARE
    ada constant uuid := 'a1000000-0000-4000-8000-000000000001';
    bo  constant uuid := 'a1000000-0000-4000-8000-000000000002';
    r   jsonb;
BEGIN
    PERFORM profile.service_friend_remove(ada, bo);

    r := public.herbmail_friend_act(ada, 'sendtest-bo', 'request');
    IF r ->> 'state' <> 'pending' THEN
        RAISE EXCEPTION 'fail: wrapper request gave %', r;
    END IF;
    r := public.herbmail_friend_act(bo, 'sendtest-ada', 'respond', true);
    IF r ->> 'state' <> 'accepted' THEN
        RAISE EXCEPTION 'fail: wrapper respond gave %', r;
    END IF;
    IF NOT profile.may_contact(ada, bo) THEN
        RAISE EXCEPTION 'fail: wrapper path did not establish contact';
    END IF;

    r := public.herbmail_friend_list(ada, 50);
    IF r::text NOT LIKE '%sendtest-bo%' THEN
        RAISE EXCEPTION 'fail: wrapper list missing the friend: %', r;
    END IF;

    -- An unknown username must not read as a successful no-op.
    r := public.herbmail_friend_act(ada, 'nobody-here-at-all', 'request');
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: request to a nonexistent user reported success';
    END IF;
    r := public.herbmail_friend_act(ada, 'sendtest-bo', 'not-an-action');
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: unknown action reported success';
    END IF;

    -- Wrappers are service_role only: they take a user id on trust.
    IF has_function_privilege('authenticated',
        'public.herbmail_friend_act(uuid, text, text, boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: authenticated can call herbmail_friend_act with any user id';
    END IF;
    IF NOT has_function_privilege('service_role',
        'public.herbmail_friend_act(uuid, text, text, boolean)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role lost herbmail_friend_act';
    END IF;

    PERFORM profile.service_friend_remove(ada, bo);
END $$;

-- The proxy surface, called for real. 20260913070000 granted and revoked on
-- these but never invoked one, so a body referencing a function that does not
-- exist passed every check -- plpgsql resolves it at execution, not creation.
DO $$
DECLARE
    ada constant uuid := 'a1000000-0000-4000-8000-000000000001';
    bo  constant uuid := 'a1000000-0000-4000-8000-000000000002';
    r   jsonb;
BEGIN
    PERFORM profile.service_friend_remove(ada, bo);

    SET LOCAL ROLE authenticated;
    -- This image's auth.uid() reads request.jwt.claim.sub, not the JSON
    -- request.jwt.claims PostgREST sets when PGRST_DB_USE_LEGACY_GUCS=false.
    -- Setting the JSON form leaves auth.uid() NULL, and a test that asserts
    -- "sees nothing" then passes for the wrong reason.
    PERFORM set_config('request.jwt.claim.sub', ada::text, true);

    r := profile.proxy_friend_request('sendtest-bo');
    IF r ->> 'state' <> 'pending' THEN
        RAISE EXCEPTION 'fail: proxy_friend_request gave %', r;
    END IF;

    r := profile.proxy_friend_request('nobody-here-at-all');
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: proxy request to a nonexistent user succeeded';
    END IF;

    PERFORM set_config('request.jwt.claim.sub', bo::text, true);
    r := profile.proxy_friend_respond('sendtest-ada', true);
    IF r ->> 'state' <> 'accepted' THEN
        RAISE EXCEPTION 'fail: proxy_friend_respond gave %', r;
    END IF;

    r := profile.proxy_friend_list(50);
    IF r::text NOT LIKE '%sendtest-ada%' THEN
        RAISE EXCEPTION 'fail: proxy_friend_list missing the friend: %', r;
    END IF;

    r := profile.proxy_block('sendtest-ada');
    IF NOT (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: proxy_block gave %', r;
    END IF;

    RESET ROLE;
    PERFORM set_config('request.jwt.claim.sub', '', true);

    IF profile.may_contact(ada, bo) THEN
        RAISE EXCEPTION 'fail: contact survived a block placed through the proxy';
    END IF;
    PERFORM profile.service_unblock(bo, ada);
END $$;

-- The read policy, asserted positively. #17308's version only checked that a
-- blocked caller sees nothing -- which a NULL auth.uid() also produces, so it
-- could not distinguish a working policy from a dead one.
DO $$
DECLARE
    ada constant uuid := 'a1000000-0000-4000-8000-000000000001';
    bo  constant uuid := 'a1000000-0000-4000-8000-000000000002';
    cy  constant uuid := 'a1000000-0000-4000-8000-000000000003';
    n   integer;
BEGIN
    PERFORM profile.service_friend_request(ada, bo);
    PERFORM profile.service_friend_respond(bo, ada, true);

    SET LOCAL ROLE authenticated;
    PERFORM set_config('request.jwt.claim.sub', ada::text, true);

    IF auth.uid() IS NULL THEN
        RAISE EXCEPTION 'fail: auth.uid() is null, every assertion below is vacuous';
    END IF;

    -- Positive: a participant sees the pair they are in.
    SELECT count(*) INTO n FROM profile.friendships AS f
     WHERE f.low_user_id = least(ada, bo) AND f.high_user_id = greatest(ada, bo);
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: participant sees % of their own pair, expected 1', n;
    END IF;

    -- A third party sees nothing of it, which is what makes the negative
    -- case below mean something.
    PERFORM set_config('request.jwt.claim.sub', cy::text, true);
    SELECT count(*) INTO n FROM profile.friendships AS f
     WHERE f.low_user_id = least(ada, bo) AND f.high_user_id = greatest(ada, bo);
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: non-participant sees the pair (% rows)', n;
    END IF;
    PERFORM set_config('request.jwt.claim.sub', ada::text, true);

    -- Negative, and now meaningful because the positive case above passed.
    RESET ROLE;
    INSERT INTO profile.blocks (blocker_id, blocked_id) VALUES (bo, ada)
    ON CONFLICT DO NOTHING;
    SET LOCAL ROLE authenticated;
    PERFORM set_config('request.jwt.claim.sub', ada::text, true);

    SELECT count(*) INTO n FROM profile.friendships AS f
     WHERE f.low_user_id = least(ada, bo) AND f.high_user_id = greatest(ada, bo);
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: blocked party still sees the friendship (% rows)', n;
    END IF;
    SELECT count(*) INTO n FROM profile.blocks WHERE blocked_id = ada;
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: blocked party can see who blocked them';
    END IF;

    RESET ROLE;
    PERFORM set_config('request.jwt.claim.sub', '', true);
    DELETE FROM profile.blocks WHERE blocker_id = bo AND blocked_id = ada;
    PERFORM profile.service_friend_remove(ada, bo);
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    ada constant uuid := 'a1000000-0000-4000-8000-000000000001';
    bo  constant uuid := 'a1000000-0000-4000-8000-000000000002';
    r   jsonb;
BEGIN
    -- Rolled back, an accepted friendship is no longer a way through.
    r := public.herbmail_outbound_prepare(ada, 'sendtest-bo@herbmail.com', 'hi', 'body', NULL);
    IF (r ->> 'ok')::boolean THEN
        RAISE EXCEPTION 'fail: friendship still allows sending after rollback';
    END IF;
END $$;
