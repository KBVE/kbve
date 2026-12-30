-- Companion test fixtures for 20260915090000_mail_ingest_recipient_cap.
-- Run via: ./test-migration.sh 20260915090000_mail_ingest_recipient_cap
--
-- Two things have to stay true at once: a normal message still lands for every
-- recipient it names, and one call cannot write to an unbounded number of
-- mailboxes. The wrapper is the only new code, so the tests are about the seam
-- -- that it delegates untouched below the cap, and that the rejected list it
-- assembles above the cap is the union of both refusal reasons.

-- SEED

DELETE FROM mail.messages
 WHERE to_addr LIKE 'capuser%@herbmail.com'
    OR from_addr = 'flood@example.com';

-- 30 real mailboxes, which is more than the cap of 25.
DO $$
DECLARE
    i integer;
BEGIN
    FOR i IN 1..30 LOOP
        INSERT INTO auth.users (id)
        VALUES (('c1000000-0000-4000-8000-' || lpad(i::text, 12, '0'))::uuid)
        ON CONFLICT (id) DO NOTHING;

        INSERT INTO profile.username (user_id, username)
        VALUES (('c1000000-0000-4000-8000-' || lpad(i::text, 12, '0'))::uuid,
                'capuser' || lpad(i::text, 2, '0'))
        ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;
    END LOOP;
END;
$$;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_rcpts    text[];
    v_result   jsonb;
    v_rows     bigint;
    i          integer;
BEGIN
    -- 1. An ordinary message is unaffected: both recipients accepted, both
    --    stored. The wrapper must be invisible below the cap.
    v_result := public.stalwart_ingest(
        'flood@example.com',
        ARRAY['capuser01@herbmail.com', 'capuser02@herbmail.com'],
        'normal', 'body', '[]'::jsonb);
    IF jsonb_array_length(v_result -> 'accepted') <> 2
       OR jsonb_array_length(v_result -> 'rejected') <> 0 THEN
        RAISE EXCEPTION 'fail: a two-recipient message should pass untouched, got %', v_result;
    END IF;
    SELECT count(*) INTO v_rows
      FROM mail.messages
     WHERE from_addr = 'flood@example.com' AND subject = 'normal';
    IF v_rows <> 2 THEN
        RAISE EXCEPTION 'fail: expected two stored rows, got %', v_rows;
    END IF;

    -- 2. Thirty recipients: twenty-five stored, five refused. The refusal is
    --    reported, not silent, so the sending MTA learns about it.
    v_rcpts := '{}';
    FOR i IN 1..30 LOOP
        v_rcpts := array_append(v_rcpts, 'capuser' || lpad(i::text, 2, '0') || '@herbmail.com');
    END LOOP;

    v_result := public.stalwart_ingest(
        'flood@example.com', v_rcpts, 'flood', 'body', '[]'::jsonb);

    IF jsonb_array_length(v_result -> 'accepted') <> 25 THEN
        RAISE EXCEPTION 'fail: expected 25 accepted, got %', v_result -> 'accepted';
    END IF;
    IF jsonb_array_length(v_result -> 'rejected') <> 5 THEN
        RAISE EXCEPTION 'fail: expected 5 rejected, got %', v_result -> 'rejected';
    END IF;

    SELECT count(*) INTO v_rows
      FROM mail.messages
     WHERE from_addr = 'flood@example.com' AND subject = 'flood';
    IF v_rows <> 25 THEN
        RAISE EXCEPTION 'fail: the cap should have bounded the rows at 25, got %', v_rows;
    END IF;

    -- 3. The split is by envelope order, not a sample: a retry of the same
    --    envelope must refuse the same addresses.
    IF NOT (v_result -> 'rejected' ? 'capuser26@herbmail.com')
       OR (v_result -> 'rejected' ? 'capuser25@herbmail.com') THEN
        RAISE EXCEPTION 'fail: the cap should cut on envelope order, got %', v_result -> 'rejected';
    END IF;

    -- 4. Both refusal reasons land in the same list. capuser99 does not exist,
    --    so it is rejected by the implementation; the tail is rejected by the
    --    wrapper. The caller sees one answer.
    v_rcpts := array_append(v_rcpts, 'capuser99@herbmail.com');
    v_result := public.stalwart_ingest(
        'flood@example.com', v_rcpts, 'mixed', 'body', '[]'::jsonb);
    IF jsonb_array_length(v_result -> 'rejected') <> 6 THEN
        RAISE EXCEPTION 'fail: unknown user and overflow should both be rejected, got %',
                        v_result -> 'rejected';
    END IF;

    -- 5. An empty envelope is not an error.
    v_result := public.stalwart_ingest(
        'flood@example.com', '{}'::text[], 'empty', 'body', '[]'::jsonb);
    IF jsonb_array_length(v_result -> 'accepted') <> 0 THEN
        RAISE EXCEPTION 'fail: an empty recipient list should accept nothing, got %', v_result;
    END IF;

    -- 6. The implementation stays off the PostgREST surface, and the public
    --    name stays on it.
    IF has_function_privilege('service_role',
            'mail.ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role can reach the uncapped implementation';
    END IF;
    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: the hook lost its grant';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    v_rcpts  text[];
    v_result jsonb;
    i        integer;
BEGIN
    -- Rollback restores the uncapped function under the public name, still
    -- callable, still storing what it accepts.
    v_rcpts := '{}';
    FOR i IN 1..30 LOOP
        v_rcpts := array_append(v_rcpts, 'capuser' || lpad(i::text, 2, '0') || '@herbmail.com');
    END LOOP;

    v_result := public.stalwart_ingest(
        'flood@example.com', v_rcpts, 'rollback', 'body', '[]'::jsonb);
    IF jsonb_array_length(v_result -> 'accepted') <> 30 THEN
        RAISE EXCEPTION 'fail: rollback should restore the uncapped ingest, got %',
                        jsonb_array_length(v_result -> 'accepted');
    END IF;

    IF EXISTS (
        SELECT 1 FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'mail' AND p.proname = 'ingest'
    ) THEN
        RAISE EXCEPTION 'fail: rollback left mail.ingest behind';
    END IF;
END;
$$;
