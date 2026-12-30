-- Companion test fixtures for 20260914010000_mail_mime_prologue.
-- Run via: ./test-migration.sh 20260914010000_mail_mime_prologue

-- SEED

INSERT INTO auth.users (id) VALUES ('b0000000-0000-4000-8000-000000000071')
ON CONFLICT (id) DO NOTHING;
INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000071', 'mimetest-ivy')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;
DELETE FROM mail.messages WHERE user_id = 'b0000000-0000-4000-8000-000000000071';

-- Stored exactly the way stalwart_ingest writes it: the top-level
-- Content-Type that declares the boundary lives in headers, and body begins
-- at the first part delimiter. A parser given only the body cannot tell this
-- is multipart.
INSERT INTO mail.messages (id, user_id, via, direction, from_addr, to_addr, subject, body, headers, message_id, received_at)
VALUES (
    'e3000000-0000-4000-8000-000000000001',
    'b0000000-0000-4000-8000-000000000071', 'smtp', 'in',
    'friend@gmail.com', 'ivy@herbmail.com', 'Hey',
    E'--BOUND123\r\nContent-Type: text/plain; charset="UTF-8"\r\n\r\nhow ya doing?\r\n--BOUND123\r\nContent-Type: text/html; charset="UTF-8"\r\n\r\n<div dir="ltr">how ya doing?</div>\r\n--BOUND123--\r\n',
    jsonb_build_array(
        jsonb_build_array('Content-Type', E'multipart/alternative; boundary="BOUND123"\r\n'),
        jsonb_build_array('Message-ID', E'<m1@mail.gmail.com>\r\n'),
        jsonb_build_array('Authentication-Results', E'mx.google.com; spf=pass\r\n')),
    '<m1@mail.gmail.com>', now() - interval '1 hour');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    ivy constant uuid := 'b0000000-0000-4000-8000-000000000071';
    mid constant uuid := 'e3000000-0000-4000-8000-000000000001';
    r   jsonb;
    v   text;
    tid uuid;
BEGIN
    v := mail.mime_prologue(jsonb_build_array(
        jsonb_build_array('Content-Type', E'multipart/alternative; boundary="B"\r\n')));
    IF v <> 'Content-Type: multipart/alternative; boundary="B"' THEN
        RAISE EXCEPTION 'fail: prologue built %L', v;
    END IF;

    -- No MIME headers at all must yield NULL, not an empty header line that
    -- would corrupt an otherwise fine body.
    IF mail.mime_prologue('[]'::jsonb) IS NOT NULL THEN
        RAISE EXCEPTION 'fail: empty headers produced a prologue';
    END IF;

    r := public.herbmail_message_get(ivy, mid);
    IF r ->> 'mime_prologue' NOT LIKE 'Content-Type: multipart/alternative%' THEN
        RAISE EXCEPTION 'fail: message_get prologue is %L', r ->> 'mime_prologue';
    END IF;

    -- The boundary the body needs must be in there, or the parser is no
    -- better off than before.
    IF r ->> 'mime_prologue' NOT LIKE '%BOUND123%' THEN
        RAISE EXCEPTION 'fail: prologue lacks the boundary';
    END IF;

    -- The rest of the header array must NOT leak: Authentication-Results is
    -- attacker-influenced and was deliberately removed from this surface.
    IF r::text ILIKE '%spf=pass%' OR r::text ILIKE '%Authentication-Results%' THEN
        RAISE EXCEPTION 'fail: authentication headers leaked to the client';
    END IF;
    IF r ? 'headers' THEN
        RAISE EXCEPTION 'fail: raw headers array exposed';
    END IF;

    SELECT thread_id INTO tid FROM mail.messages WHERE id = mid;
    r := public.herbmail_thread_get(ivy, tid, 100);
    IF (r -> 'messages' -> 0 ->> 'mime_prologue') NOT LIKE '%BOUND123%' THEN
        RAISE EXCEPTION 'fail: thread_get prologue is %L',
            r -> 'messages' -> 0 ->> 'mime_prologue';
    END IF;
    IF r::text ILIKE '%spf=pass%' THEN
        RAISE EXCEPTION 'fail: authentication headers leaked through thread_get';
    END IF;

    -- The thread LIST preview needs the prologue too, or the inbox shows
    -- "Content-Type: text/plain" as the preview text for every Gmail message.
    r := public.herbmail_thread_list(ivy, 50, NULL, NULL, NULL);
    IF (r -> 0 ->> 'last_mime_prologue') NOT LIKE '%BOUND123%' THEN
        RAISE EXCEPTION 'fail: thread_list prologue is %L', r -> 0 ->> 'last_mime_prologue';
    END IF;
    IF r::text ILIKE '%spf=pass%' THEN
        RAISE EXCEPTION 'fail: authentication headers leaked through thread_list';
    END IF;
END $$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    ivy constant uuid := 'b0000000-0000-4000-8000-000000000071';
    mid constant uuid := 'e3000000-0000-4000-8000-000000000001';
    r   jsonb;
BEGIN
    r := public.herbmail_message_get(ivy, mid);
    IF r ? 'mime_prologue' THEN
        RAISE EXCEPTION 'fail: prologue survived rollback';
    END IF;
    IF NOT (r ? 'body') THEN
        RAISE EXCEPTION 'fail: rollback broke message_get';
    END IF;
END $$;
