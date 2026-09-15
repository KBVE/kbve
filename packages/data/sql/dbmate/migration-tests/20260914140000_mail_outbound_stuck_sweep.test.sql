-- Companion test fixtures for 20260914140000_mail_outbound_stuck_sweep.
-- Run via: ./test-migration.sh 20260914140000_mail_outbound_stuck_sweep
--
-- The sweep has to move exactly one population: outbound rows still 'queued'
-- past the cutoff. Everything else -- fresh sends still in flight, inbound
-- mail, rows already resolved -- must survive it untouched, because the whole
-- point is to run unattended every five minutes.

-- SEED

DELETE FROM mail.messages
 WHERE user_id = 'b0000000-0000-4000-8000-000000000051';

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000051')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000051', 'sweeptest-kim')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, status, received_at)
VALUES
    -- Abandoned: queued, outbound, well past the cutoff.
    ('f0000000-0000-4000-8000-000000000001',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'out', 'kim@herbmail.com', 'friend@example.com',
     'stuck', 'body', 'queued', now() - interval '2 hours'),

    -- In flight: queued but recent. A sweep must not fail a send that is
    -- still legitimately mid-relay.
    ('f0000000-0000-4000-8000-000000000002',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'out', 'kim@herbmail.com', 'friend@example.com',
     'in flight', 'body', 'queued', now() - interval '10 seconds'),

    -- Already resolved: old, but the sender recorded a result.
    ('f0000000-0000-4000-8000-000000000003',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'out', 'kim@herbmail.com', 'friend@example.com',
     'sent', 'body', 'sent', now() - interval '3 hours'),

    -- Inbound, and old. Inbound rows are not part of the send lifecycle at all.
    ('f0000000-0000-4000-8000-000000000004',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'in', 'friend@example.com', 'kim@herbmail.com',
     'inbound', 'body', 'processed', now() - interval '3 hours');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    stuck     constant uuid := 'f0000000-0000-4000-8000-000000000001';
    in_flight constant uuid := 'f0000000-0000-4000-8000-000000000002';
    resolved  constant uuid := 'f0000000-0000-4000-8000-000000000003';
    inbound   constant uuid := 'f0000000-0000-4000-8000-000000000004';
    swept     bigint;
    r         record;
BEGIN
    -- The return value counts every stuck row in the database, and this one is
    -- shared with the fixtures every other migration test leaves behind. So
    -- assert on what happened to these rows, not on a global total -- an
    -- environment-dependent number here is a test that fails for the wrong
    -- reason later.
    swept := mail.sweep_stuck_outbound();
    IF swept < 1 THEN
        RAISE EXCEPTION 'fail: the sweep found nothing, expected at least this test''s row';
    END IF;

    SELECT status, error INTO r FROM mail.messages WHERE id = stuck;
    IF r.status <> 'failed' THEN
        RAISE EXCEPTION 'fail: stuck row should be failed, is %', r.status;
    END IF;
    -- The error has to say the outcome is unknown, not assert non-delivery:
    -- the row may have been relayed before the sender died.
    IF r.error IS NULL OR r.error NOT LIKE '%unknown%' THEN
        RAISE EXCEPTION 'fail: stuck row should record an unknown outcome, got %', r.error;
    END IF;

    SELECT status INTO r FROM mail.messages WHERE id = in_flight;
    IF r.status <> 'queued' THEN
        RAISE EXCEPTION 'fail: a recent send must stay queued, is %', r.status;
    END IF;

    SELECT status, error INTO r FROM mail.messages WHERE id = resolved;
    IF r.status <> 'sent' OR r.error IS NOT NULL THEN
        RAISE EXCEPTION 'fail: a resolved row must be untouched, got % %', r.status, r.error;
    END IF;

    SELECT status INTO r FROM mail.messages WHERE id = inbound;
    IF r.status <> 'processed' THEN
        RAISE EXCEPTION 'fail: inbound mail must be untouched, is %', r.status;
    END IF;

    -- Idempotent: nothing left to do on a second pass.
    swept := mail.sweep_stuck_outbound();
    IF swept <> 0 THEN
        RAISE EXCEPTION 'fail: second sweep should be a no-op, swept %', swept;
    END IF;

    -- The interval floors at one minute, so even a mistaken zero cannot reach
    -- a send that is still in flight.
    swept := mail.sweep_stuck_outbound(interval '0 seconds');
    IF swept <> 0 THEN
        RAISE EXCEPTION 'fail: a zero interval must still floor at a minute, swept %', swept;
    END IF;
    SELECT status INTO r FROM mail.messages WHERE id = in_flight;
    IF r.status <> 'queued' THEN
        RAISE EXCEPTION 'fail: the floor did not protect the in-flight send, is %', r.status;
    END IF;

    -- No PostgREST role may call it; it is cron's, not an API surface.
    IF has_function_privilege('anon', 'mail.sweep_stuck_outbound(interval)', 'EXECUTE')
       OR has_function_privilege('authenticated', 'mail.sweep_stuck_outbound(interval)', 'EXECUTE')
       OR has_function_privilege('service_role', 'mail.sweep_stuck_outbound(interval)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: sweep is executable by a PostgREST role';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'mail' AND p.proname = 'sweep_stuck_outbound' AND p.prosecdef
    ) THEN
        RAISE EXCEPTION 'fail: sweep must be SECURITY DEFINER';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'mail' AND p.proname = 'sweep_stuck_outbound'
    ) THEN
        RAISE EXCEPTION 'fail: rollback left the sweep behind';
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_indexes
         WHERE schemaname = 'mail' AND indexname = 'messages_outbound_queued_received_idx'
    ) THEN
        RAISE EXCEPTION 'fail: rollback left the index behind';
    END IF;

    -- Rows the sweep already moved stay moved: rollback removes the mechanism,
    -- it does not un-fail mail.
    IF NOT EXISTS (
        SELECT 1 FROM mail.messages
         WHERE id = 'f0000000-0000-4000-8000-000000000001' AND status = 'failed'
    ) THEN
        RAISE EXCEPTION 'fail: rollback should not revert swept rows';
    END IF;
END;
$$;
