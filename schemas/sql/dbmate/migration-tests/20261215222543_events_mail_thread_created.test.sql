-- Companion test fixtures for 20261215222543_events_mail_thread_created.
-- Run via: ./test-migration.sh 20261215222543_events_mail_thread_created

-- SEED

INSERT INTO auth.users (id)
VALUES ('b0000000-0000-4000-8000-000000000081')
ON CONFLICT (id) DO NOTHING;

DELETE FROM events.endpoints WHERE user_id = 'b0000000-0000-4000-8000-000000000081';
DELETE FROM events.outbox WHERE user_id = 'b0000000-0000-4000-8000-000000000081';
DELETE FROM mail.messages WHERE user_id = 'b0000000-0000-4000-8000-000000000081';

-- ASSERT_AFTER_UP

DO $$
DECLARE
    ivy     constant uuid := 'b0000000-0000-4000-8000-000000000081';
    first   uuid;
    ep      uuid;
    n       integer;
    payload jsonb;
BEGIN
    INSERT INTO events.endpoints (user_id, url, secret, types)
    VALUES (ivy, 'https://hooks.example.com/threads', 's', ARRAY['mail.thread.created'])
    RETURNING id INTO ep;
    INSERT INTO events.endpoints (user_id, url, secret, types)
    VALUES (ivy, 'https://hooks.example.com/twice', 's', ARRAY['mail.thread.created', 'mail.thread.created']);

    -- 1. A message that starts a thread emits mail.thread.created and mail.message.received.
    INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, message_id)
    VALUES (ivy, 'smtp', 'in', 'friend@example.com', 'ivy@herbmail.com', 'plans', 'hi', '<t1@example.com>')
    RETURNING id INTO first;
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = ivy AND type = 'mail.thread.created';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected 1 thread.created, got %', n; END IF;
    SELECT o.payload INTO payload FROM events.outbox o WHERE o.user_id = ivy AND o.type = 'mail.thread.created';
    IF payload ->> 'thread_id' IS DISTINCT FROM first::text
       OR payload ->> 'direction' IS DISTINCT FROM 'in'
       OR payload ? 'body' THEN
        RAISE EXCEPTION 'fail: unexpected thread payload %', payload;
    END IF;
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = ivy AND type = 'mail.message.received';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected 1 received, got %', n; END IF;

    -- 2. Only the subscribed type is fanned out to the endpoint.
    SELECT count(*) INTO n FROM events.deliveries WHERE endpoint_id = ep;
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected 1 delivery to the thread endpoint, got %', n; END IF;

    -- 3. A reply joins the thread and does not create another.
    INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, message_id, in_reply_to)
    VALUES (ivy, 'smtp', 'in', 'friend@example.com', 'ivy@herbmail.com', 're: plans', 'more', '<t2@example.com>', '<t1@example.com>');
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = ivy AND type = 'mail.thread.created';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: a reply created a thread (% events)', n; END IF;

    -- 4. A status change never creates a thread.
    UPDATE mail.messages SET status = 'processed' WHERE id = first;
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = ivy AND type = 'mail.thread.created';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: an update created a thread (% events)', n; END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
DECLARE
    ivy constant uuid := 'b0000000-0000-4000-8000-000000000081';
    n   integer;
BEGIN
    IF EXISTS (SELECT 1 FROM events.outbox WHERE type = 'mail.thread.created') THEN
        RAISE EXCEPTION 'fail: thread.created events survived rollback';
    END IF;
    IF EXISTS (SELECT 1 FROM events.endpoints WHERE 'mail.thread.created' = ANY (types)) THEN
        RAISE EXCEPTION 'fail: an endpoint still subscribes to thread.created';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM events.endpoints
                    WHERE url = 'https://hooks.example.com/twice' AND types = ARRAY['*'] AND NOT active) THEN
        RAISE EXCEPTION 'fail: a doubly subscribed endpoint was not switched off';
    END IF;

    INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, message_id)
    VALUES (ivy, 'smtp', 'in', 'other@example.com', 'ivy@herbmail.com', 'fresh', 'hi', '<t3@example.com>');
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = ivy AND type = 'mail.thread.created';
    IF n <> 0 THEN RAISE EXCEPTION 'fail: rolled-back trigger still emits thread.created'; END IF;

    BEGIN
        INSERT INTO events.endpoints (user_id, url, secret, types)
        VALUES (ivy, 'https://hooks.example.com/x', 's', ARRAY['mail.thread.created']);
        RAISE EXCEPTION 'fail: thread.created still accepted as a type';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
END
$$;
