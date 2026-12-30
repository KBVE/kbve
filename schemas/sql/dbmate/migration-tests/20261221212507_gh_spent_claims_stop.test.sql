-- Companion test fixtures for 20261221212507_gh_spent_claims_stop.
-- Run via: ./test-migration.sh 20261221212507_gh_spent_claims_stop
--
-- After up: a claim that expires on attempt 25 dead-letters and is not handed
-- out, one on attempt 24 gets its last try, a live claim is left alone, and a
-- requeued event gets a try; a Discord message is claimed once, however old
-- and unfinalized the claim.
-- After down: both are handed out again.

-- SEED

DELETE FROM gh.comment_mirror WHERE owner = 'mtspent';
DELETE FROM gh.issue WHERE owner = 'mtspent';
INSERT INTO gh.issue (owner, repo, number, title, state, html_url, github_created_at, github_updated_at)
VALUES ('mtspent', 'r', 1, 'issue', 'open', 'https://example.invalid/1',
        timestamptz '2026-01-01', timestamptz '2026-01-02');

INSERT INTO gh.issue_event (owner, repo, number, event_type, payload, delivery_state,
                            claimed_at, claim_token, delivery_attempts, last_error, created_at)
VALUES
    ('mtspent', 'r', 1, 'spent',    '{}', 1, now() - interval '1 hour', gen_random_uuid(), 25, 'boom', timestamptz '2026-01-01'),
    ('mtspent', 'r', 1, 'last_try', '{}', 1, now() - interval '1 hour', gen_random_uuid(), 24, NULL,   timestamptz '2026-01-01'),
    ('mtspent', 'r', 1, 'live',     '{}', 1, now(),                     gen_random_uuid(), 25, NULL,   timestamptz '2026-01-01'),
    ('mtspent', 'r', 1, 'requeued', '{}', 0, NULL,                      NULL,              25, NULL,   timestamptz '2026-01-01');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_got TEXT[];
    v_ev  gh.issue_event;
BEGIN
    SELECT array_agg(c.event_type ORDER BY c.event_type) INTO v_got
      FROM gh.claim_undelivered_events(250, 300) c WHERE c.owner = 'mtspent';
    IF v_got IS DISTINCT FROM ARRAY['last_try', 'requeued'] THEN
        RAISE EXCEPTION 'fail: the claim handed out %', v_got;
    END IF;

    SELECT * INTO v_ev FROM gh.issue_event WHERE owner = 'mtspent' AND event_type = 'spent';
    IF v_ev.delivery_state <> 3 OR v_ev.claim_token IS NOT NULL OR v_ev.claimed_at IS NOT NULL
       OR v_ev.delivery_attempts <> 25
       OR v_ev.last_error IS DISTINCT FROM 'lease expired on attempt 25; boom' THEN
        RAISE EXCEPTION 'fail: the spent event was left as %', v_ev;
    END IF;
    SELECT * INTO v_ev FROM gh.issue_event WHERE owner = 'mtspent' AND event_type = 'live';
    IF v_ev.delivery_state <> 1 OR v_ev.delivery_attempts <> 25 THEN
        RAISE EXCEPTION 'fail: a live claim was touched: %', v_ev;
    END IF;

    UPDATE gh.issue_event SET claimed_at = now() - interval '1 hour'
     WHERE owner = 'mtspent' AND event_type IN ('last_try', 'requeued');
    IF EXISTS (SELECT 1 FROM gh.claim_undelivered_events(250, 300) c WHERE c.owner = 'mtspent') THEN
        RAISE EXCEPTION 'fail: a spent event was handed out again';
    END IF;
    IF (SELECT count(*) FROM gh.issue_event WHERE owner = 'mtspent' AND delivery_state = 3) <> 3 THEN
        RAISE EXCEPTION 'fail: the expired events did not all dead-letter';
    END IF;
    SELECT * INTO v_ev FROM gh.issue_event WHERE owner = 'mtspent' AND event_type = 'last_try';
    IF v_ev.last_error IS DISTINCT FROM 'lease expired on attempt 25' THEN
        RAISE EXCEPTION 'fail: last_error reads %', v_ev.last_error;
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT gh.claim_comment_mirror(910001, 910000, 'mtspent', 'r', 1, 'discord_to_github', 'a') THEN
        RAISE EXCEPTION 'fail: a new message was not claimed';
    END IF;
    IF gh.claim_comment_mirror(910001, 910000, 'mtspent', 'r', 1, 'discord_to_github', 'a') THEN
        RAISE EXCEPTION 'fail: a live claim was handed out twice';
    END IF;
    UPDATE gh.comment_mirror SET claim_expires_at = now() - interval '1 hour' WHERE discord_message_id = 910001;
    IF gh.claim_comment_mirror(910001, 910000, 'mtspent', 'r', 1, 'discord_to_github', 'a') THEN
        RAISE EXCEPTION 'fail: an unfinalized claim was handed out again';
    END IF;
    IF NOT gh.set_comment_mirror_github_id(910001, 910002) THEN
        RAISE EXCEPTION 'fail: a late finalize was refused';
    END IF;

    IF has_function_privilege('anon', 'gh.claim_undelivered_events(integer,integer)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'gh.claim_comment_mirror(bigint,bigint,text,text,integer,text,text,integer)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'gh.claim_undelivered_events(integer,integer)', 'EXECUTE')
       OR NOT has_function_privilege('service_role', 'gh.claim_comment_mirror(bigint,bigint,text,text,integer,text,text,integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: a claim is callable by the wrong roles';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    UPDATE gh.issue_event
       SET delivery_state = 1, claimed_at = now() - interval '1 hour', claim_token = gen_random_uuid()
     WHERE owner = 'mtspent' AND event_type = 'spent';
    IF NOT EXISTS (SELECT 1 FROM gh.claim_undelivered_events(250, 300) c
                    WHERE c.owner = 'mtspent' AND c.event_type = 'spent') THEN
        RAISE EXCEPTION 'fail: down still dead-letters a spent claim';
    END IF;

    PERFORM gh.claim_comment_mirror(910003, 910000, 'mtspent', 'r', 1, 'discord_to_github', 'a');
    UPDATE gh.comment_mirror SET claim_expires_at = now() - interval '1 hour' WHERE discord_message_id = 910003;
    IF NOT gh.claim_comment_mirror(910003, 910000, 'mtspent', 'r', 1, 'discord_to_github', 'a') THEN
        RAISE EXCEPTION 'fail: down still refuses an expired claim';
    END IF;

    DELETE FROM gh.comment_mirror WHERE owner = 'mtspent';
    DELETE FROM gh.issue WHERE owner = 'mtspent';
END
$$;
