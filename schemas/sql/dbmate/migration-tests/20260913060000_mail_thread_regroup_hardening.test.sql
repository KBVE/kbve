-- Companion test fixtures for 20260913060000_mail_thread_regroup_hardening.
-- Run via: ./test-migration.sh 20260913060000_mail_thread_regroup_hardening

-- SEED

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000042')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000042', 'hdrtest-jon')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

DELETE FROM mail.messages
 WHERE user_id = 'b0000000-0000-4000-8000-000000000042';

-- Three shapes a sender can build out of headers alone: a pair of messages
-- replying to each other with two more hanging off the pair, two messages
-- sharing one Message-ID, and a pile that all claim one id and reply to it.
-- The last shape ran past a sixty second timeout on the previous walk.
INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, message_id, in_reply_to, received_at)
VALUES
    ('f0000000-0000-4000-8000-00000000000a',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'loop@example.com', 'jon@herbmail.com',
     'cycle', 'a', '<cyc-a@example.com>', '<cyc-b@example.com>', now() - interval '9 hours'),
    ('f0000000-0000-4000-8000-00000000000b',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'loop@example.com', 'jon@herbmail.com',
     'cycle', 'b', '<cyc-b@example.com>', '<cyc-a@example.com>', now() - interval '8 hours'),
    ('f0000000-0000-4000-8000-00000000000c',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'loop@example.com', 'jon@herbmail.com',
     'cycle', 'c', '<cyc-c@example.com>', '<cyc-a@example.com>', now() - interval '7 hours'),
    ('f0000000-0000-4000-8000-00000000000d',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'loop@example.com', 'jon@herbmail.com',
     'cycle', 'd', '<cyc-d@example.com>', '<cyc-c@example.com>', now() - interval '6 hours'),

    ('f0000000-0000-4000-8000-000000000011',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'dup@example.com', 'jon@herbmail.com',
     'dup', 'earlier', '<dup@example.com>', NULL, now() - interval '5 hours'),
    ('f0000000-0000-4000-8000-000000000012',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'dup@example.com', 'jon@herbmail.com',
     'dup', 'later', '<dup@example.com>', NULL, now() - interval '4 hours'),
    ('f0000000-0000-4000-8000-000000000013',
     'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'dup@example.com', 'jon@herbmail.com',
     'dup', 'child', '<dup-child@example.com>', '<dup@example.com>', now() - interval '3 hours');

INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, message_id, in_reply_to, received_at)
SELECT 'b0000000-0000-4000-8000-000000000042', 'smtp', 'in', 'bomb@example.com', 'jon@herbmail.com',
       'bomb', 'bomb ' || i, '<bomb@example.com>', '<bomb@example.com>',
       now() - interval '2 hours' + (i * interval '1 minute')
  FROM generate_series(1, 8) AS i;

-- Scramble the groupings so the migration has to do the work rather than
-- inheriting what the insert trigger already decided.
UPDATE mail.messages
   SET thread_id = id
 WHERE user_id = 'b0000000-0000-4000-8000-000000000042';

-- ASSERT_AFTER_UP

DO $$
DECLARE
    jon constant uuid := 'b0000000-0000-4000-8000-000000000042';
    n   integer;
    tid uuid;
    v   text;
BEGIN
    -- Reaching this line at all is the bomb assertion: eight rows sharing an
    -- id and replying to it did not finish inside sixty seconds before.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages WHERE user_id = jon AND subject = 'bomb';
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: bomb rows split across % threads', n;
    END IF;

    -- A reply cycle has no deepest member, so rooting by depth gave each of
    -- the pair its partner and split one conversation in two.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages WHERE user_id = jon AND subject = 'cycle';
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: reply cycle split across % threads', n;
    END IF;

    -- The cycle roots on its earliest member, not on whichever partner the
    -- walk happened to stop at.
    SELECT thread_id INTO tid
      FROM mail.messages WHERE id = 'f0000000-0000-4000-8000-00000000000d';
    IF tid <> 'f0000000-0000-4000-8000-00000000000a' THEN
        RAISE EXCEPTION 'fail: cycle rooted on %, expected its earliest message', tid;
    END IF;

    -- Two messages share one Message-ID, so the parent join matches both. The
    -- child must land on the earlier one, which is the parent the live trigger
    -- picks, rather than on whichever row the plan emitted first.
    SELECT thread_id INTO tid
      FROM mail.messages WHERE id = 'f0000000-0000-4000-8000-000000000013';
    IF tid <> 'f0000000-0000-4000-8000-000000000011' THEN
        RAISE EXCEPTION 'fail: duplicate parent resolved to %, expected the earlier row', tid;
    END IF;

    -- A repeated header resolves to the first occurrence.
    v := mail.header_value(
        '[["Message-ID","<first@x>"],["Message-ID","<second@x>"]]'::jsonb, 'message-id');
    IF v <> '<first@x>' THEN
        RAISE EXCEPTION 'fail: repeated header gave %, expected the first', v;
    END IF;

    -- Ingest is reached with the service key; the restated grant must not have
    -- locked its only caller out.
    IF NOT has_function_privilege('service_role',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role lost EXECUTE on stalwart_ingest';
    END IF;
    IF has_function_privilege('anon',
            'public.stalwart_ingest(text, text[], text, text, jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: anon can execute stalwart_ingest';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    jon constant uuid := 'b0000000-0000-4000-8000-000000000042';
    n   integer;
BEGIN
    -- Regrouped threads are data and must outlive the rollback.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages WHERE user_id = jon AND subject = 'cycle';
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: rollback ungrouped the cycle into % threads', n;
    END IF;

    SELECT count(*) INTO n FROM mail.messages WHERE user_id = jon;
    IF n < 15 THEN
        RAISE EXCEPTION 'fail: rollback destroyed messages, % left', n;
    END IF;
END $$;
