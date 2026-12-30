-- Companion test fixtures for 20261120030000_events_schema_init.
--
-- The claims: mail that lands, sends or fails becomes an event with one
-- delivery per matching endpoint; the deliverer claims, retries with backoff
-- and switches an endpoint off after 50 straight failures; a user manages
-- only their own endpoints; and no API role can read the secrets.

-- SEED

GRANT USAGE ON SCHEMA auth TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION auth.uid() TO anon, authenticated, service_role;
CREATE OR REPLACE FUNCTION auth.uid()
RETURNS UUID
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT NULLIF(
        COALESCE(
            current_setting('request.jwt.claim.sub', true),
            (NULLIF(current_setting('request.jwt.claims', true), '')::jsonb)->>'sub'
        ),
        ''
    )::UUID;
$$;

DELETE FROM mail.messages
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000061',
                   'b0000000-0000-4000-8000-000000000062');

INSERT INTO auth.users (id)
VALUES
    ('b0000000-0000-4000-8000-000000000061'),
    ('b0000000-0000-4000-8000-000000000062')
ON CONFLICT (id) DO NOTHING;

INSERT INTO profile.username (user_id, username)
VALUES
    ('b0000000-0000-4000-8000-000000000061', 'evtest-mia'),
    ('b0000000-0000-4000-8000-000000000062', 'evtest-ned')
ON CONFLICT (user_id) DO UPDATE SET username = EXCLUDED.username;

-- ASSERT_AFTER_UP

DO $$
DECLARE
    mia  constant uuid := 'b0000000-0000-4000-8000-000000000061';
    ned  constant uuid := 'b0000000-0000-4000-8000-000000000062';
    ep   jsonb;
    ep2  jsonb;
    c    jsonb;
    d    uuid;
    ok   boolean;
    n    integer;
BEGIN
    -- 1. Mia, by session, registers an endpoint for received mail and one for everything.
    PERFORM set_config('request.jwt.claims', json_build_object('sub', mia, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    ep := public.kbve_webhook_create('https://hooks.example.com/mail', ARRAY['mail.message.received']);
    IF ep ->> 'secret' !~ '^whsec_[A-Za-z0-9_-]{32}$' THEN
        RAISE EXCEPTION 'fail: unexpected secret %', ep ->> 'secret';
    END IF;
    ep2 := public.kbve_webhook_create('https://hooks.example.com/all', ARRAY['*']);
    IF public.kbve_webhook_list()::text LIKE '%whsec_%' THEN
        RAISE EXCEPTION 'fail: list leaked a secret';
    END IF;

    -- Bad URLs are refused.
    ok := false;
    BEGIN PERFORM public.kbve_webhook_create('http://insecure.example.com', ARRAY['*']);
    EXCEPTION WHEN check_violation THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: http url accepted'; END IF;
    ok := false;
    BEGIN PERFORM public.kbve_webhook_create('https://user:pw@example.com/', ARRAY['*']);
    EXCEPTION WHEN check_violation THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: credentials in url accepted'; END IF;

    -- 2. Ned cannot see, change or delete Mia's endpoints.
    PERFORM set_config('request.jwt.claims', json_build_object('sub', ned, 'role', 'authenticated')::text, true);
    IF jsonb_array_length(public.kbve_webhook_list()) <> 0 THEN
        RAISE EXCEPTION 'fail: ned sees mias endpoints';
    END IF;
    IF public.kbve_webhook_delete((ep ->> 'id')::uuid) THEN
        RAISE EXCEPTION 'fail: ned deleted mias endpoint';
    END IF;
    IF public.kbve_webhook_rotate((ep ->> 'id')::uuid) IS NOT NULL THEN
        RAISE EXCEPTION 'fail: ned rotated mias secret';
    END IF;

    -- 3. No API role can read the secrets table.
    EXECUTE 'RESET ROLE';
    EXECUTE 'SET LOCAL ROLE service_role';
    ok := false;
    BEGIN PERFORM 1 FROM events.endpoints;
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: service_role read events.endpoints'; END IF;
    EXECUTE 'RESET ROLE';

    -- 4. Mail lands for Mia: one event, delivered to both her endpoints.
    INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, message_id)
    VALUES (mia, 'smtp', 'in', 'friend@example.com', 'mia@herbmail.com', 'hello', 'hi', '<e1@example.com>');
    SELECT count(*) INTO n FROM events.outbox WHERE user_id = mia AND type = 'mail.message.received';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected 1 received event, got %', n; END IF;
    IF (SELECT payload ? 'body' FROM events.outbox WHERE user_id = mia AND type = 'mail.message.received') THEN
        RAISE EXCEPTION 'fail: payload carries a body';
    END IF;
    SELECT count(*) INTO n FROM events.deliveries dl JOIN events.outbox o ON o.id = dl.event_id WHERE o.user_id = mia;
    IF n <> 2 THEN RAISE EXCEPTION 'fail: expected 2 deliveries, got %', n; END IF;

    -- An outbound send that fails (as the stuck-send sweep fails it) reaches only the '*' endpoint.
    INSERT INTO mail.messages (user_id, via, direction, from_addr, to_addr, subject, body, status)
    VALUES (mia, 'smtp', 'out', 'mia@herbmail.com', 'friend@example.com', 're: hello', 'yo', 'queued');
    UPDATE mail.messages SET status = 'failed' WHERE user_id = mia AND direction = 'out';
    SELECT count(*) INTO n FROM events.deliveries dl JOIN events.outbox o ON o.id = dl.event_id
     WHERE o.user_id = mia AND o.type = 'mail.message.failed';
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected 1 failed-send delivery (to *), got %', n; END IF;

    -- 5. The deliverer claims them with url and secret; claimed rows are leased.
    EXECUTE 'SET LOCAL ROLE service_role';
    c := public.service_webhook_claim(10);
    IF jsonb_array_length(c) <> 3 OR NOT (c -> 0 ? 'secret') THEN
        RAISE EXCEPTION 'fail: expected 3 claims with secrets, got %', c;
    END IF;
    IF jsonb_array_length(public.service_webhook_claim(10)) <> 0 THEN
        RAISE EXCEPTION 'fail: leased deliveries were claimed twice';
    END IF;

    -- A failure backs off; a success clears the endpoint's failure count.
    d := (c -> 0 ->> 'delivery_id')::uuid;
    PERFORM public.service_webhook_result(d, false, 500, 'boom');
    EXECUTE 'RESET ROLE';
    IF (SELECT status FROM events.deliveries WHERE id = d) <> 'pending'
       OR (SELECT next_at FROM events.deliveries WHERE id = d) < now() + interval '25 seconds' THEN
        RAISE EXCEPTION 'fail: a first failure should back off ~30s';
    END IF;
    EXECUTE 'SET LOCAL ROLE service_role';
    PERFORM public.service_webhook_result((c -> 1 ->> 'delivery_id')::uuid, true, 200, NULL);
    EXECUTE 'RESET ROLE';
    IF (SELECT status FROM events.deliveries WHERE id = (c -> 1 ->> 'delivery_id')::uuid) <> 'delivered' THEN
        RAISE EXCEPTION 'fail: a 2xx should mark delivered';
    END IF;

    -- 6. Fifty failures in a row switch the endpoint off.
    UPDATE events.endpoints SET failures = 49 WHERE id = (ep ->> 'id')::uuid;
    UPDATE events.deliveries SET status = 'sending' WHERE endpoint_id = (ep ->> 'id')::uuid;
    PERFORM public.service_webhook_result(dl.id, false, 503, 'down')
       FROM events.deliveries dl WHERE dl.endpoint_id = (ep ->> 'id')::uuid LIMIT 1;
    IF (SELECT active FROM events.endpoints WHERE id = (ep ->> 'id')::uuid) THEN
        RAISE EXCEPTION 'fail: 50 straight failures should switch the endpoint off';
    END IF;

    -- Saving it again turns it back on with a clean count.
    PERFORM set_config('request.jwt.claims', json_build_object('sub', mia, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    PERFORM public.kbve_webhook_update((ep ->> 'id')::uuid, 'https://hooks.example.com/mail', ARRAY['mail.message.received'], true);
    EXECUTE 'RESET ROLE';
    IF (SELECT failures FROM events.endpoints WHERE id = (ep ->> 'id')::uuid) <> 0 THEN
        RAISE EXCEPTION 'fail: saving should reset failures';
    END IF;

    -- 7. A ping reaches only the endpoint asked for.
    EXECUTE 'SET LOCAL ROLE authenticated';
    IF NOT public.kbve_webhook_test((ep2 ->> 'id')::uuid) THEN
        RAISE EXCEPTION 'fail: ping refused for own endpoint';
    END IF;
    EXECUTE 'RESET ROLE';
    SELECT count(*) INTO n FROM events.deliveries dl JOIN events.outbox o ON o.id = dl.event_id WHERE o.type = 'ping' AND o.user_id = mia;
    IF n <> 1 THEN RAISE EXCEPTION 'fail: expected one ping delivery, got %', n; END IF;

    -- 8. anon reaches none of it.
    PERFORM set_config('request.jwt.claims', '', true);
    EXECUTE 'SET LOCAL ROLE anon';
    ok := false;
    BEGIN PERFORM public.kbve_webhook_list();
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: anon could list webhooks'; END IF;
    ok := false;
    BEGIN PERFORM public.service_webhook_claim(1);
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: anon could claim deliveries'; END IF;
    EXECUTE 'RESET ROLE';
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'events') THEN
        RAISE EXCEPTION 'fail: events schema survived rollback';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_trigger WHERE tgname = 'messages_emit_event') THEN
        RAISE EXCEPTION 'fail: mail trigger survived rollback';
    END IF;
END
$$;
