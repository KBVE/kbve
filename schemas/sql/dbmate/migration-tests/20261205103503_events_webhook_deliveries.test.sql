-- Companion test fixtures for 20261205103503_events_webhook_deliveries.
-- Run via: ./test-migration.sh 20261205103503_events_webhook_deliveries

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

INSERT INTO auth.users (id)
VALUES
    ('b0000000-0000-4000-8000-000000000071'),
    ('b0000000-0000-4000-8000-000000000072')
ON CONFLICT (id) DO NOTHING;

DELETE FROM events.endpoints
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000071',
                   'b0000000-0000-4000-8000-000000000072');
DELETE FROM events.outbox
 WHERE user_id IN ('b0000000-0000-4000-8000-000000000071',
                   'b0000000-0000-4000-8000-000000000072');

-- ASSERT_AFTER_UP

DO $$
DECLARE
    mia  constant uuid := 'b0000000-0000-4000-8000-000000000071';
    ned  constant uuid := 'b0000000-0000-4000-8000-000000000072';
    ep   uuid;
    epn  uuid;
    log  jsonb;
    ok   boolean;
BEGIN
    PERFORM set_config('request.jwt.claims', json_build_object('sub', mia, 'role', 'authenticated')::text, true);
    EXECUTE 'SET LOCAL ROLE authenticated';
    ep := (public.kbve_webhook_create('https://hooks.example.com/log', ARRAY['*']) ->> 'id')::uuid;
    PERFORM public.kbve_webhook_test(ep);
    PERFORM public.kbve_webhook_test(ep);

    PERFORM set_config('request.jwt.claims', json_build_object('sub', ned, 'role', 'authenticated')::text, true);
    epn := (public.kbve_webhook_create('https://hooks.example.com/ned', ARRAY['*']) ->> 'id')::uuid;
    PERFORM public.kbve_webhook_test(epn);

    -- 1. Mia sees her two attempts, with ids, type, status and times only.
    PERFORM set_config('request.jwt.claims', json_build_object('sub', mia, 'role', 'authenticated')::text, true);
    log := public.kbve_webhook_deliveries(ep);
    IF jsonb_array_length(log) <> 2 OR log -> 0 ->> 'type' <> 'ping' OR log -> 0 ->> 'status' <> 'pending' THEN
        RAISE EXCEPTION 'fail: expected two pending pings, got %', log;
    END IF;
    IF (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(log -> 0) k)
       <> ARRAY['attempt', 'created_at', 'event_id', 'id', 'next_at', 'response_status', 'status', 'type'] THEN
        RAISE EXCEPTION 'fail: unexpected fields %', log -> 0;
    END IF;
    IF jsonb_array_length(public.kbve_webhook_deliveries(ep, 1)) <> 1 THEN
        RAISE EXCEPTION 'fail: limit not applied';
    END IF;

    -- 2. Ned sees his own log and nothing of Mia's.
    PERFORM set_config('request.jwt.claims', json_build_object('sub', ned, 'role', 'authenticated')::text, true);
    IF jsonb_array_length(public.kbve_webhook_deliveries(ep)) <> 0 THEN
        RAISE EXCEPTION 'fail: ned read mias deliveries';
    END IF;
    IF jsonb_array_length(public.kbve_webhook_deliveries(epn)) <> 1 THEN
        RAISE EXCEPTION 'fail: ned cannot read his own deliveries';
    END IF;

    -- 3. The tables stay closed to authenticated.
    ok := false;
    BEGIN PERFORM 1 FROM events.deliveries;
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: authenticated read events.deliveries'; END IF;
    ok := false;
    BEGIN PERFORM 1 FROM events.outbox;
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: authenticated read events.outbox'; END IF;

    -- 4. No session, no log.
    PERFORM set_config('request.jwt.claims', '', true);
    ok := false;
    BEGIN PERFORM public.kbve_webhook_deliveries(ep);
    EXCEPTION WHEN invalid_authorization_specification THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: deliveries read without a session'; END IF;
    EXECUTE 'RESET ROLE';

    EXECUTE 'SET LOCAL ROLE anon';
    ok := false;
    BEGIN PERFORM public.kbve_webhook_deliveries(ep);
    EXCEPTION WHEN insufficient_privilege THEN ok := true; END;
    IF NOT ok THEN RAISE EXCEPTION 'fail: anon could read deliveries'; END IF;
    EXECUTE 'RESET ROLE';

    IF has_function_privilege('service_role', 'public.kbve_webhook_deliveries(uuid, integer)', 'EXECUTE') THEN
        RAISE EXCEPTION 'fail: service_role can execute a session RPC';
    END IF;
END
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF to_regprocedure('public.kbve_webhook_deliveries(uuid, integer)') IS NOT NULL THEN
        RAISE EXCEPTION 'fail: kbve_webhook_deliveries survived rollback';
    END IF;
END
$$;
