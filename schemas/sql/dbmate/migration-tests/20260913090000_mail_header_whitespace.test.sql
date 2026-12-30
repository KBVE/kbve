-- Companion test fixtures for 20260913090000_mail_header_whitespace.
-- Run via: ./test-migration.sh 20260913090000_mail_header_whitespace

-- SEED

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000051')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000051', 'crlftest-mia')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

DELETE FROM mail.messages
 WHERE user_id = 'b0000000-0000-4000-8000-000000000051';

-- Header values as they are actually stored: each keeps the line terminator
-- it arrived with, and References is folded across lines the way RFC 5322
-- folds a long header. 20260913050000's fixtures omitted both, which is why
-- it passed while recovering nothing in production.
INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, headers, received_at)
VALUES
    ('e1000000-0000-4000-8000-000000000001',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'in', 'friend@gmail.com', 'mia@herbmail.com',
     'Hey', 'first',
     jsonb_build_array(
        jsonb_build_array('Message-ID', E'<aaa@mail.gmail.com>\r\n'),
        jsonb_build_array('Subject', E'Hey\r\n')),
     now() - interval '3 hours'),

    ('e1000000-0000-4000-8000-000000000002',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'in', 'friend@gmail.com', 'mia@herbmail.com',
     'Re: Hey', 'second',
     jsonb_build_array(
        jsonb_build_array('Message-ID', E'<bbb@mail.gmail.com>\r\n'),
        jsonb_build_array('In-Reply-To', E'<aaa@mail.gmail.com>\r\n')),
     now() - interval '2 hours'),

    -- References folded across three lines, no In-Reply-To.
    ('e1000000-0000-4000-8000-000000000003',
     'b0000000-0000-4000-8000-000000000051', 'smtp', 'in', 'friend@gmail.com', 'mia@herbmail.com',
     'Re: Hey', 'third',
     jsonb_build_array(
        jsonb_build_array('Message-ID', E'<ccc@mail.gmail.com>\r\n'),
        jsonb_build_array('References',
            E'<aaa@mail.gmail.com>\r\n <bbb@mail.gmail.com>\r\n')),
     now() - interval '1 hour');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    mia  constant uuid := 'b0000000-0000-4000-8000-000000000051';
    root constant uuid := 'e1000000-0000-4000-8000-000000000001';
    v    text;
    n    integer;
BEGIN
    -- The exact failure in production: extraction worked, validation refused.
    v := mail.header_value(
        jsonb_build_array(jsonb_build_array('Message-ID', E'<x@y>\r\n')), 'message-id');
    IF v <> '<x@y>' THEN
        RAISE EXCEPTION 'fail: terminator survived header_value, got %L', v;
    END IF;
    IF mail.clean_message_id(v) IS NULL THEN
        RAISE EXCEPTION 'fail: a real stored id still fails validation';
    END IF;

    -- Folded headers unfold rather than keeping newlines inside the value.
    v := mail.header_value(
        jsonb_build_array(jsonb_build_array('References', E'<a@b>\r\n <c@d>\r\n')), 'references');
    IF v <> '<a@b> <c@d>' THEN
        RAISE EXCEPTION 'fail: folded header not unfolded, got %L', v;
    END IF;

    SELECT message_id INTO v FROM mail.messages WHERE id = root;
    IF v <> '<aaa@mail.gmail.com>' THEN
        RAISE EXCEPTION 'fail: backfill did not recover message_id, got %L', v;
    END IF;

    SELECT count(*) INTO n
      FROM mail.messages WHERE user_id = mia AND message_id IS NULL;
    IF n <> 0 THEN
        RAISE EXCEPTION 'fail: % rows still have no message_id', n;
    END IF;

    SELECT in_reply_to INTO v
      FROM mail.messages WHERE id = 'e1000000-0000-4000-8000-000000000003';
    IF v <> '<bbb@mail.gmail.com>' THEN
        RAISE EXCEPTION 'fail: folded References gave %L', v;
    END IF;

    -- The bug the user reported: three messages, one conversation.
    SELECT count(DISTINCT thread_id) INTO n
      FROM mail.messages WHERE user_id = mia;
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: conversation still split across % threads', n;
    END IF;

    SELECT thread_id INTO v FROM mail.messages WHERE id = root;
    IF v::uuid <> root THEN
        RAISE EXCEPTION 'fail: thread rooted on %, expected the first message', v;
    END IF;

    n := jsonb_array_length(public.herbmail_thread_list(mia, 50, NULL, NULL, NULL));
    IF n <> 1 THEN
        RAISE EXCEPTION 'fail: inbox shows % rows, expected 1', n;
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    mia constant uuid := 'b0000000-0000-4000-8000-000000000051';
    n   integer;
BEGIN
    -- Recovered ids are data and outlive the rollback.
    SELECT count(*) INTO n
      FROM mail.messages WHERE user_id = mia AND message_id IS NOT NULL;
    IF n <> 3 THEN
        RAISE EXCEPTION 'fail: rollback discarded recovered ids, % left', n;
    END IF;
END $$;
