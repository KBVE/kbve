-- Companion test fixtures for 20261216110711_mail_receive_rules.
-- Run via: ./test-migration.sh 20261216110711_mail_receive_rules

-- SEED

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000091')
ON CONFLICT (id) DO NOTHING;

DELETE FROM profile.username WHERE user_id = 'b0000000-0000-4000-8000-000000000091';
INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000091', 'rulesuser');

DELETE FROM events.endpoints WHERE user_id = 'b0000000-0000-4000-8000-000000000091';
DELETE FROM events.outbox WHERE user_id = 'b0000000-0000-4000-8000-000000000091';
DELETE FROM mail.messages WHERE user_id = 'b0000000-0000-4000-8000-000000000091';

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000092'),
       ('b0000000-0000-4000-8000-000000000093')
ON CONFLICT (id) DO NOTHING;

DELETE FROM profile.username WHERE user_id IN ('b0000000-0000-4000-8000-000000000092',
                                               'b0000000-0000-4000-8000-000000000093');
INSERT INTO profile.username (user_id, username)
VALUES ('b0000000-0000-4000-8000-000000000092', 'sentowner'),
       ('b0000000-0000-4000-8000-000000000093', 'sentother');

DELETE FROM events.endpoints WHERE user_id IN ('b0000000-0000-4000-8000-000000000092',
                                               'b0000000-0000-4000-8000-000000000093');
DELETE FROM events.outbox WHERE user_id IN ('b0000000-0000-4000-8000-000000000092',
                                            'b0000000-0000-4000-8000-000000000093');
DELETE FROM mail.messages WHERE user_id IN ('b0000000-0000-4000-8000-000000000092',
                                            'b0000000-0000-4000-8000-000000000093');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    me   constant uuid := 'b0000000-0000-4000-8000-000000000091';
    n    integer;
    res  jsonb;
    rows jsonb;
BEGIN
    INSERT INTO events.endpoints (user_id, url, secret, types)
    VALUES (me, 'https://hooks.example.com/all', 's', ARRAY['*']);

    -- 1. No rules: mail is delivered and fans out.
    res := public.stalwart_ingest('a@friend.example', ARRAY['rulesuser@herbmail.com'], 'one', 'hi',
                                  '[["Message-ID", "<r1@friend.example>"]]'::jsonb, true,
                                  'a@friend.example', false);
    IF jsonb_array_length(res -> 'accepted') <> 1 THEN RAISE EXCEPTION 'fail: plain mail not accepted %', res; END IF;
    IF EXISTS (SELECT 1 FROM mail.messages WHERE user_id = me AND blocked) THEN
        RAISE EXCEPTION 'fail: mail blocked with no rules';
    END IF;

    -- 2. A domain block covers subdomains, the envelope and the From: header; it is
    --    accepted, kept under Blocked, and emits nothing.
    INSERT INTO mail.receive_rules (user_id, action, pattern) VALUES (me, 'block', 'spam.example');
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = me;
    res := public.stalwart_ingest('x@mx.spam.example', ARRAY['rulesuser@herbmail.com'], 'buy', 'now',
                                  '[["Message-ID", "<r2@spam.example>"]]'::jsonb, true,
                                  'x@mx.spam.example', true);
    IF jsonb_array_length(res -> 'accepted') <> 1 THEN RAISE EXCEPTION 'fail: blocked mail not accepted %', res; END IF;
    PERFORM public.stalwart_ingest('ok@other.example', ARRAY['rulesuser@herbmail.com'], 'spoof', 'x',
                                   '[["Message-ID", "<r3@other.example>"]]'::jsonb, true,
                                   'boss@spam.example', false);
    IF (SELECT count(*) FROM mail.messages WHERE user_id = me AND blocked) <> 2 THEN
        RAISE EXCEPTION 'fail: expected 2 blocked rows';
    END IF;
    IF (SELECT count(*) FROM events.outbox WHERE user_id = me) <> n THEN
        RAISE EXCEPTION 'fail: blocked mail emitted an event';
    END IF;
    IF EXISTS (SELECT 1 FROM events.deliveries d JOIN events.outbox o ON o.id = d.event_id
                WHERE o.user_id = me AND o.payload ->> 'from' LIKE '%spam.example') THEN
        RAISE EXCEPTION 'fail: blocked mail reached a webhook';
    END IF;

    -- 3. Blocked rows show only under Blocked.
    rows := mail.inbox_list(me);
    IF jsonb_array_length(rows) <> 1 THEN RAISE EXCEPTION 'fail: inbox shows blocked mail %', rows; END IF;
    rows := mail.thread_list(me);
    IF jsonb_array_length(rows) <> 1 THEN RAISE EXCEPTION 'fail: threads show blocked mail %', rows; END IF;
    rows := mail.blocked_list(me);
    IF jsonb_array_length(rows) <> 2 THEN RAISE EXCEPTION 'fail: Blocked lists % rows', jsonb_array_length(rows); END IF;
    IF (mail.mailbox_stats(me) ->> 'inbound')::int <> 1 THEN RAISE EXCEPTION 'fail: stats count blocked mail'; END IF;
    IF NOT (mail.inbox_list(me) -> 0 ? 'sent_by') THEN RAISE EXCEPTION 'fail: inbox_list dropped sent_by'; END IF;
    IF (SELECT count(*) FROM pg_proc WHERE proname = 'herbmail_outbound_prepare') <> 1 THEN
        RAISE EXCEPTION 'fail: outbound_prepare has a second overload';
    END IF;
    IF NOT (mail.thread_get(me, (SELECT thread_id FROM mail.messages WHERE user_id = me AND NOT blocked LIMIT 1))
            -> 'messages' -> 0 ? 'sent_by') THEN
        RAISE EXCEPTION 'fail: thread_get dropped sent_by';
    END IF;

    -- 4. Once an allow rule exists, only a DKIM-aligned From: it matches gets in,
    --    and block still beats allow.
    INSERT INTO mail.receive_rules (user_id, action, pattern) VALUES (me, 'allow', 'friend.example');
    INSERT INTO mail.receive_rules (user_id, action, pattern) VALUES (me, 'allow', 'x@spam.example');
    IF mail.receive_blocked(me, 'a@friend.example', 'a@friend.example', true) THEN
        RAISE EXCEPTION 'fail: aligned allowed sender blocked';
    END IF;
    IF NOT mail.receive_blocked(me, 'a@friend.example', 'a@friend.example', false) THEN
        RAISE EXCEPTION 'fail: allow trusted an unaligned From:';
    END IF;
    IF NOT mail.receive_blocked(me, 'a@friend.example', 'a@stranger.example', true) THEN
        RAISE EXCEPTION 'fail: unlisted sender delivered under an allow list';
    END IF;
    IF NOT mail.receive_blocked(me, 'x@spam.example', 'x@spam.example', true) THEN
        RAISE EXCEPTION 'fail: allow beat block';
    END IF;
    IF mail.receive_blocked(me, 'a@notfriend.example', 'a@notfriend.example', true) = false THEN
        RAISE EXCEPTION 'fail: a domain rule matched a lookalike domain';
    END IF;

    -- 5. Address rules match the whole address only.
    DELETE FROM mail.receive_rules WHERE user_id = me;
    INSERT INTO mail.receive_rules (user_id, action, pattern) VALUES (me, 'block', 'bob@x.example');
    IF NOT mail.receive_blocked(me, 'bob@x.example', NULL, false) THEN RAISE EXCEPTION 'fail: address block missed'; END IF;
    IF mail.receive_blocked(me, 'bob2@x.example', NULL, false) THEN RAISE EXCEPTION 'fail: address block overmatched'; END IF;
    IF NOT mail.receive_blocked(me, 'ok@other.example', 'friend@ok.example,bob@x.example', false) THEN
        RAISE EXCEPTION 'fail: a blocked second From: author got through';
    END IF;
    IF mail.receive_blocked(me, 'ok@other.example', 'friend@ok.example,carol@x.example', false) THEN
        RAISE EXCEPTION 'fail: an unlisted author list was blocked';
    END IF;

    -- 6. A caller that does not send the new arguments still lands mail.
    res := public.stalwart_ingest('c@old.example', ARRAY['rulesuser@herbmail.com'], 'old', 'x',
                                  '[["Message-ID", "<r4@old.example>"]]'::jsonb, false);
    IF jsonb_array_length(res -> 'accepted') <> 1 THEN RAISE EXCEPTION 'fail: six-argument call refused'; END IF;

    -- 8. A visible reply to blocked mail starts its own thread and announces it.
    PERFORM public.stalwart_ingest('bob@x.example', ARRAY['rulesuser@herbmail.com'], 'Invoice', 'x',
                                   '[["Message-ID", "<r6@x.example>"]]'::jsonb, true, 'bob@x.example', false);
    DELETE FROM mail.receive_rules WHERE user_id = me;
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = me AND type = 'mail.thread.created';
    PERFORM public.stalwart_ingest('bob@x.example', ARRAY['rulesuser@herbmail.com'], 'Re: Invoice', 'y',
                                   '[["Message-ID", "<r7@x.example>"], ["In-Reply-To", "<r6@x.example>"]]'::jsonb,
                                   true, 'bob@x.example', false);
    IF NOT EXISTS (SELECT 1 FROM mail.messages WHERE user_id = me AND subject = 'Re: Invoice'
                      AND NOT blocked AND thread_id = id) THEN
        RAISE EXCEPTION 'fail: visible reply joined a blocked thread';
    END IF;
    IF (SELECT count(*) FROM events.outbox WHERE user_id = me AND type = 'mail.thread.created') <> n + 1 THEN
        RAISE EXCEPTION 'fail: no mail.thread.created for the visible reply';
    END IF;

    -- 9. Blocked mail is no consent to reply: step 2 stored a verified, blocked row.
    res := public.herbmail_outbound_prepare(me, 'x@mx.spam.example', 's', 'b');
    IF res ->> 'reason' IS DISTINCT FROM 'not_a_reply' THEN
        RAISE EXCEPTION 'fail: blocked mail granted reply consent %', res;
    END IF;

    -- 7. Bad patterns are refused by the table.
    BEGIN
        INSERT INTO mail.receive_rules (user_id, action, pattern) VALUES (me, 'block', '%');
        RAISE EXCEPTION 'fail: wildcard pattern accepted';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
END
$$;

-- mail.message.sent: once per sent message, to its owner's endpoint, with that
-- endpoint's secret and only the documented payload; a failed send emits none.
-- services/workflows/src/webhooks.rs tests the signature over this claim.
DO $$
DECLARE
    owner_id constant uuid := 'b0000000-0000-4000-8000-000000000092';
    other_id constant uuid := 'b0000000-0000-4000-8000-000000000093';
    ep     uuid;
    good   uuid;
    bad    uuid;
    n      integer;
    claims jsonb;
    c      jsonb;
    want   jsonb;
BEGIN
    INSERT INTO events.endpoints (user_id, url, secret, types)
    VALUES (owner_id, 'https://hooks.example.com/sent', 'whsec_owner', ARRAY['mail.message.sent'])
    RETURNING id INTO ep;
    INSERT INTO events.endpoints (user_id, url, secret, types)
    VALUES (owner_id, 'https://hooks.example.com/received', 'whsec_received', ARRAY['mail.message.received']),
           (other_id, 'https://hooks.example.com/other', 'whsec_other', ARRAY['*']);

    PERFORM public.stalwart_ingest('pen@example.com', ARRAY['sentowner@herbmail.com'], 'raid', 'when?',
                                   '[["Message-ID", "<s1@example.com>"]]'::jsonb, true,
                                   'pen@example.com', true);
    good := (public.herbmail_outbound_prepare(owner_id, 'pen@example.com', 're: raid', 'BODY-MARKER') ->> 'id')::uuid;
    bad  := (public.herbmail_outbound_prepare(owner_id, 'pen@example.com', 're: raid', 'BODY-MARKER') ->> 'id')::uuid;
    IF good IS NULL OR bad IS NULL THEN RAISE EXCEPTION 'fail: outbound_prepare refused the reply'; END IF;
    UPDATE mail.messages SET headers = '[["Bcc", "hidden@example.com"]]'::jsonb WHERE id IN (good, bad);

    IF EXISTS (SELECT 1 FROM events.outbox WHERE user_id = owner_id AND type = 'mail.message.sent') THEN
        RAISE EXCEPTION 'fail: a queued message emitted mail.message.sent';
    END IF;

    PERFORM public.herbmail_outbound_mark(bad, 'failed', NULL, 'refused for hidden@example.com');
    IF NOT EXISTS (SELECT 1 FROM mail.messages WHERE id = bad AND status = 'failed') THEN
        RAISE EXCEPTION 'fail: the failed send was not recorded';
    END IF;
    IF EXISTS (SELECT 1 FROM events.outbox WHERE user_id = owner_id AND type = 'mail.message.sent') THEN
        RAISE EXCEPTION 'fail: a failed send emitted mail.message.sent';
    END IF;

    PERFORM public.herbmail_outbound_mark(good, 'sent', '<s2@herbmail.com>');
    PERFORM public.herbmail_outbound_mark(good, 'sent', '<s2@herbmail.com>');
    UPDATE mail.messages SET status = 'sent' WHERE id = good;
    SELECT count(*) INTO n FROM events.outbox
     WHERE type = 'mail.message.sent' AND user_id IN (owner_id, other_id);
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected 1 mail.message.sent, got %', n; END IF;

    claims := public.service_webhook_claim(100);
    SELECT count(*) INTO n FROM jsonb_array_elements(claims) AS e
     WHERE e -> 'event' ->> 'type' = 'mail.message.sent';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected 1 sent delivery, got %', n; END IF;
    SELECT e INTO c FROM jsonb_array_elements(claims) AS e
     WHERE e -> 'event' ->> 'type' = 'mail.message.sent';
    IF (SELECT endpoint_id FROM events.deliveries WHERE id = (c ->> 'delivery_id')::uuid) <> ep
       OR c ->> 'url' <> 'https://hooks.example.com/sent' OR c ->> 'secret' <> 'whsec_owner' THEN
        RAISE EXCEPTION 'fail: the sent event went to another endpoint %', c;
    END IF;
    IF EXISTS (SELECT 1 FROM events.deliveries d JOIN events.endpoints e ON e.id = d.endpoint_id
                WHERE e.user_id = other_id) THEN
        RAISE EXCEPTION 'fail: another user received the owner''s event';
    END IF;

    SELECT jsonb_build_object(
               'message_id', m.id, 'thread_id', m.thread_id,
               'from', 'sentowner@herbmail.com', 'to', 'pen@example.com', 'subject', 're: raid',
               'received_at', m.received_at, 'sent_at', m.sent_at)
      INTO want FROM mail.messages AS m WHERE m.id = good AND m.sent_at IS NOT NULL;
    IF c -> 'event' -> 'data' IS DISTINCT FROM want THEN
        RAISE EXCEPTION 'fail: sent payload % is not the documented %', c -> 'event' -> 'data', want;
    END IF;
    IF (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(c -> 'event') AS k)
       IS DISTINCT FROM ARRAY['created_at', 'data', 'id', 'type'] THEN
        RAISE EXCEPTION 'fail: undocumented event fields %', c -> 'event';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    me constant uuid := 'b0000000-0000-4000-8000-000000000091';
BEGIN
    IF to_regclass('mail.receive_rules') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: receive_rules survived rollback';
    END IF;
    IF EXISTS (SELECT 1 FROM information_schema.columns
                WHERE table_schema = 'mail' AND table_name = 'messages' AND column_name = 'blocked') THEN
        RAISE EXCEPTION 'fail: blocked column survived rollback';
    END IF;
    IF (SELECT count(*) FROM mail.messages WHERE user_id = me) <> 6 THEN
        RAISE EXCEPTION 'fail: rollback lost mail';
    END IF;
    IF NOT (mail.inbox_list(me) -> 0 ? 'sent_by') THEN RAISE EXCEPTION 'fail: rollback dropped sent_by from inbox_list'; END IF;
    IF (SELECT count(*) FROM pg_proc WHERE proname = 'herbmail_outbound_prepare') <> 1 THEN
        RAISE EXCEPTION 'fail: rollback left a second outbound_prepare overload';
    END IF;
    IF NOT (mail.thread_get(me, (SELECT thread_id FROM mail.messages WHERE user_id = me LIMIT 1))
            -> 'messages' -> 0 ? 'sent_by') THEN
        RAISE EXCEPTION 'fail: rollback dropped sent_by from thread_get';
    END IF;
    PERFORM public.stalwart_ingest('d@down.example', ARRAY['rulesuser@herbmail.com'], 'down', 'x',
                                   '[["Message-ID", "<r5@down.example>"]]'::jsonb, false);
END
$$;
