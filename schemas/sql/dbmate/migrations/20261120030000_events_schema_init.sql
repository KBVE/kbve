-- migrate:up

-- ============================================================
-- EVENTS — signed webhooks for KBVE accounts
--
-- A user registers https endpoints and receives events as they happen, so
-- an agent stops polling. Plan: docs/plans/kbve-webhooks (GitLab #39).
--
-- Producers write into events.outbox inside their own transaction, so an
-- event exists exactly when its cause committed, and fan it out to each
-- matching endpoint as a delivery. services/workflows claims due deliveries,
-- signs and POSTs them (jedi::webhook) and records the result here. pg_net is
-- not used: the database can reach cluster-internal addresses, and SQL
-- cannot pin a resolved public IP.
--
-- Mail is the first producer, by trigger on mail.messages, which sees inbound
-- mail, sends, and failures the stuck-send sweep makes alike. Payloads carry
-- ids and headers only, never a body: the receiver fetches the message with
-- its API key, so a leaked endpoint log leaks no mail.
--
-- The endpoint secret is an HMAC key the deliverer must read back, so it is
-- stored as discordsh.listing_hooks.secret is: in a table no API role can
-- read, reachable only through the definer functions below.
--
-- Depends on: 20261120020000_pgrst_reload_on_ddl (no NOTIFY needed here)
-- ============================================================

CREATE SCHEMA IF NOT EXISTS events;
REVOKE ALL ON SCHEMA events FROM PUBLIC, anon, authenticated, service_role;

CREATE TABLE events.endpoints (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    url         text        NOT NULL CHECK (url ~ '^https://[^/@\s]+(/\S*)?$' AND char_length(url) <= 2048),
    secret      text        NOT NULL,
    types       text[]      NOT NULL CHECK (
                                cardinality(types) > 0
                                AND types <@ ARRAY['*', 'mail.message.received', 'mail.message.sent', 'mail.message.failed']::text[]
                            ),
    active      boolean     NOT NULL DEFAULT true,
    failures    integer     NOT NULL DEFAULT 0,
    last_status integer,
    last_at     timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX endpoints_user_idx ON events.endpoints (user_id);

CREATE TABLE events.outbox (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    type       text        NOT NULL,
    payload    jsonb       NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX outbox_created_idx ON events.outbox (created_at);
-- Deleting an account cascades here; without this the cascade scans the outbox.
CREATE INDEX outbox_user_idx ON events.outbox (user_id);

CREATE TABLE events.deliveries (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    event_id        uuid        NOT NULL REFERENCES events.outbox (id) ON DELETE CASCADE,
    endpoint_id     uuid        NOT NULL REFERENCES events.endpoints (id) ON DELETE CASCADE,
    status          text        NOT NULL DEFAULT 'pending'
                                CHECK (status IN ('pending', 'sending', 'delivered', 'failed')),
    attempt         integer     NOT NULL DEFAULT 0,
    next_at         timestamptz NOT NULL DEFAULT now(),
    response_status integer,
    last_error      text,
    UNIQUE (event_id, endpoint_id)
);
CREATE INDEX deliveries_due_idx ON events.deliveries (next_at) WHERE status IN ('pending', 'sending');
CREATE INDEX deliveries_endpoint_idx ON events.deliveries (endpoint_id);

ALTER TABLE events.endpoints ENABLE ROW LEVEL SECURITY;
ALTER TABLE events.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE events.deliveries ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON events.endpoints, events.outbox, events.deliveries FROM PUBLIC, anon, authenticated, service_role;

-- ===========================================
-- EMIT
-- ===========================================

CREATE OR REPLACE FUNCTION events.emit(p_user_id uuid, p_type text, p_payload jsonb)
RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_id uuid;
BEGIN
    INSERT INTO events.outbox (user_id, type, payload)
    VALUES (p_user_id, p_type, p_payload)
    RETURNING id INTO v_id;

    INSERT INTO events.deliveries (event_id, endpoint_id)
    SELECT v_id, e.id
      FROM events.endpoints e
     WHERE e.user_id = p_user_id
       AND e.active
       AND (p_type = ANY (e.types) OR '*' = ANY (e.types));

    RETURN v_id;
END;
$$;

CREATE OR REPLACE FUNCTION events.mail_message_event()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_type text;
BEGIN
    IF TG_OP = 'INSERT' AND NEW.direction = 'in' THEN
        v_type := 'mail.message.received';
    ELSIF TG_OP = 'UPDATE' AND NEW.direction = 'out'
          AND OLD.status IS DISTINCT FROM NEW.status
          AND NEW.status IN ('sent', 'failed') THEN
        v_type := 'mail.message.' || NEW.status;
    ELSE
        RETURN NULL;
    END IF;

    PERFORM events.emit(NEW.user_id, v_type, jsonb_build_object(
        'message_id',  NEW.id,
        'thread_id',   NEW.thread_id,
        'from',        NEW.from_addr,
        'to',          NEW.to_addr,
        'subject',     NEW.subject,
        'received_at', NEW.received_at,
        'sent_at',     NEW.sent_at
    ));
    RETURN NULL;
END;
$$;

CREATE TRIGGER messages_emit_event
    AFTER INSERT OR UPDATE OF status ON mail.messages
    FOR EACH ROW EXECUTE FUNCTION events.mail_message_event();

-- ===========================================
-- MANAGEMENT (session only, like API keys)
-- ===========================================

CREATE OR REPLACE FUNCTION events.endpoint_json(e events.endpoints)
RETURNS jsonb
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT jsonb_build_object(
        'id', e.id, 'url', e.url, 'types', to_jsonb(e.types), 'active', e.active,
        'failures', e.failures, 'last_status', e.last_status, 'last_at', e.last_at,
        'created_at', e.created_at
    );
$$;

CREATE OR REPLACE FUNCTION events.new_secret()
RETURNS text
LANGUAGE sql
VOLATILE
SET search_path = ''
AS $$
    SELECT 'whsec_' || translate(encode(extensions.gen_random_bytes(24), 'base64'), '+/', '-_');
$$;

CREATE OR REPLACE FUNCTION public.kbve_webhook_create(p_url text, p_types text[])
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
    v_row events.endpoints;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    IF (SELECT count(*) FROM events.endpoints WHERE user_id = v_uid) >= 5 THEN
        RAISE EXCEPTION 'too many endpoints; delete one first' USING ERRCODE = '54000';
    END IF;
    INSERT INTO events.endpoints (user_id, url, secret, types)
    VALUES (v_uid, btrim(p_url), events.new_secret(), ARRAY(SELECT DISTINCT unnest(p_types) ORDER BY 1))
    RETURNING * INTO v_row;
    -- The only time the secret leaves the database for the user.
    RETURN events.endpoint_json(v_row) || jsonb_build_object('secret', v_row.secret);
END;
$$;

CREATE OR REPLACE FUNCTION public.kbve_webhook_list()
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    RETURN COALESCE((
        SELECT jsonb_agg(events.endpoint_json(e) ORDER BY e.created_at DESC)
          FROM events.endpoints e WHERE e.user_id = v_uid
    ), '[]'::jsonb);
END;
$$;

-- Saving turns an endpoint back on and clears its failure count, as ballot's
-- hooks do.
CREATE OR REPLACE FUNCTION public.kbve_webhook_update(p_id uuid, p_url text, p_types text[], p_active boolean)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
    v_row events.endpoints;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    UPDATE events.endpoints
       SET url = btrim(p_url),
           types = ARRAY(SELECT DISTINCT unnest(p_types) ORDER BY 1),
           active = p_active,
           failures = CASE WHEN p_active THEN 0 ELSE failures END
     WHERE id = p_id AND user_id = v_uid
    RETURNING * INTO v_row;
    IF NOT FOUND THEN
        RETURN NULL;
    END IF;
    RETURN events.endpoint_json(v_row);
END;
$$;

CREATE OR REPLACE FUNCTION public.kbve_webhook_rotate(p_id uuid)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
    v_secret text := events.new_secret();
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    UPDATE events.endpoints SET secret = v_secret WHERE id = p_id AND user_id = v_uid;
    RETURN CASE WHEN FOUND THEN v_secret END;
END;
$$;

CREATE OR REPLACE FUNCTION public.kbve_webhook_delete(p_id uuid)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid uuid := (SELECT auth.uid());
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    DELETE FROM events.endpoints WHERE id = p_id AND user_id = v_uid;
    RETURN FOUND;
END;
$$;

-- A ping to one endpoint, so a user can check their receiver end to end.
CREATE OR REPLACE FUNCTION public.kbve_webhook_test(p_id uuid)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid   uuid := (SELECT auth.uid());
    v_event uuid;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM events.endpoints WHERE id = p_id AND user_id = v_uid) THEN
        RETURN false;
    END IF;
    INSERT INTO events.outbox (user_id, type, payload)
    VALUES (v_uid, 'ping', jsonb_build_object('endpoint_id', p_id))
    RETURNING id INTO v_event;
    INSERT INTO events.deliveries (event_id, endpoint_id) VALUES (v_event, p_id);
    RETURN true;
END;
$$;

-- ===========================================
-- DELIVERY (service_role only: the deliverer in services/workflows)
-- ===========================================

-- Claims up to p_limit due deliveries. A claim is a 5-minute lease, so a
-- deliverer that dies mid-send leaves them to be retried, not lost.
CREATE OR REPLACE FUNCTION public.service_webhook_claim(p_limit integer DEFAULT 20)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_out jsonb;
BEGIN
    -- A data-modifying WITH must be the statement itself, not a subquery.
    WITH due AS (
        SELECT d.id
          FROM events.deliveries d
          JOIN events.endpoints e ON e.id = d.endpoint_id
         WHERE d.status IN ('pending', 'sending')
           AND d.next_at <= now()
           AND e.active
         ORDER BY d.next_at
         LIMIT least(greatest(coalesce(p_limit, 20), 1), 100)
         FOR UPDATE OF d SKIP LOCKED
    ), claimed AS (
        UPDATE events.deliveries d
           SET status = 'sending', attempt = d.attempt + 1, next_at = now() + interval '5 minutes'
          FROM due
         WHERE d.id = due.id
        RETURNING d.*
    )
    SELECT jsonb_agg(jsonb_build_object(
               'delivery_id', c.id,
               'attempt',     c.attempt,
               'url',         e.url,
               'secret',      e.secret,
               'event', jsonb_build_object('id', o.id, 'type', o.type, 'created_at', o.created_at, 'data', o.payload)
           ))
      INTO v_out
      FROM claimed c
      JOIN events.endpoints e ON e.id = c.endpoint_id
      JOIN events.outbox o ON o.id = c.event_id;
    RETURN COALESCE(v_out, '[]'::jsonb);
END;
$$;

-- Backoff after attempt n: 30s, 2m, 10m, 1h, 6h, then the delivery fails.
-- An endpoint is switched off after 50 failed attempts in a row.
CREATE OR REPLACE FUNCTION public.service_webhook_result(
    p_delivery_id uuid,
    p_ok          boolean,
    p_status      integer,
    p_error       text
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_d       events.deliveries;
    v_backoff interval[] := ARRAY[interval '30 seconds', interval '2 minutes', interval '10 minutes', interval '1 hour', interval '6 hours'];
BEGIN
    SELECT * INTO v_d FROM events.deliveries WHERE id = p_delivery_id FOR UPDATE;
    IF NOT FOUND THEN
        RETURN;
    END IF;

    IF p_ok THEN
        UPDATE events.deliveries
           SET status = 'delivered', response_status = p_status, last_error = NULL
         WHERE id = v_d.id;
        UPDATE events.endpoints
           SET failures = 0, last_status = p_status, last_at = now()
         WHERE id = v_d.endpoint_id;
        RETURN;
    END IF;

    UPDATE events.deliveries
       SET status = CASE WHEN v_d.attempt >= cardinality(v_backoff) + 1 THEN 'failed' ELSE 'pending' END,
           next_at = now() + coalesce(v_backoff[v_d.attempt], interval '0'),
           response_status = p_status,
           last_error = left(p_error, 500)
     WHERE id = v_d.id;
    UPDATE events.endpoints
       SET failures = failures + 1,
           last_status = p_status,
           last_at = now(),
           active = active AND failures + 1 < 50
     WHERE id = v_d.endpoint_id;
END;
$$;

-- ===========================================
-- OWNERSHIP AND GRANTS
-- ===========================================

ALTER FUNCTION events.emit(uuid, text, jsonb) OWNER TO postgres;
ALTER FUNCTION events.mail_message_event() OWNER TO postgres;
ALTER FUNCTION events.endpoint_json(events.endpoints) OWNER TO postgres;
ALTER FUNCTION events.new_secret() OWNER TO postgres;
ALTER FUNCTION public.kbve_webhook_create(text, text[]) OWNER TO postgres;
ALTER FUNCTION public.kbve_webhook_list() OWNER TO postgres;
ALTER FUNCTION public.kbve_webhook_update(uuid, text, text[], boolean) OWNER TO postgres;
ALTER FUNCTION public.kbve_webhook_rotate(uuid) OWNER TO postgres;
ALTER FUNCTION public.kbve_webhook_delete(uuid) OWNER TO postgres;
ALTER FUNCTION public.kbve_webhook_test(uuid) OWNER TO postgres;
ALTER FUNCTION public.service_webhook_claim(integer) OWNER TO postgres;
ALTER FUNCTION public.service_webhook_result(uuid, boolean, integer, text) OWNER TO postgres;

REVOKE ALL ON FUNCTION events.emit(uuid, text, jsonb) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION events.mail_message_event() FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION events.endpoint_json(events.endpoints) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION events.new_secret() FROM PUBLIC, anon, authenticated, service_role;

REVOKE ALL ON FUNCTION public.kbve_webhook_create(text, text[]) FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.kbve_webhook_list() FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.kbve_webhook_update(uuid, text, text[], boolean) FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.kbve_webhook_rotate(uuid) FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.kbve_webhook_delete(uuid) FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.kbve_webhook_test(uuid) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.kbve_webhook_create(text, text[]) TO authenticated;
GRANT EXECUTE ON FUNCTION public.kbve_webhook_list() TO authenticated;
GRANT EXECUTE ON FUNCTION public.kbve_webhook_update(uuid, text, text[], boolean) TO authenticated;
GRANT EXECUTE ON FUNCTION public.kbve_webhook_rotate(uuid) TO authenticated;
GRANT EXECUTE ON FUNCTION public.kbve_webhook_delete(uuid) TO authenticated;
GRANT EXECUTE ON FUNCTION public.kbve_webhook_test(uuid) TO authenticated;

REVOKE ALL ON FUNCTION public.service_webhook_claim(integer) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.service_webhook_result(uuid, boolean, integer, text) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.service_webhook_claim(integer) TO service_role;
GRANT EXECUTE ON FUNCTION public.service_webhook_result(uuid, boolean, integer, text) TO service_role;

-- Events are a delivery mechanism, not a record: a week is enough to retry.
-- Same guard as wallet-sweep-expired-coupons: skip where pg_cron is absent,
-- and unschedule first so a re-run does not double the job.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid) FROM cron.job WHERE jobname = 'events-outbox-prune';
        PERFORM cron.schedule(
            'events-outbox-prune',
            '17 4 * * *',
            $cron$DELETE FROM events.outbox WHERE created_at < now() - interval '7 days'$cron$
        );
    END IF;
END
$$;

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_class
         WHERE relnamespace = 'events'::regnamespace AND relkind = 'r' AND NOT relrowsecurity
    ) THEN
        RAISE EXCEPTION 'every events table must have RLS enabled';
    END IF;
    IF has_table_privilege('service_role', 'events.endpoints', 'SELECT')
       OR has_table_privilege('authenticated', 'events.endpoints', 'SELECT') THEN
        RAISE EXCEPTION 'events.endpoints holds secrets and must not be readable by an API role';
    END IF;
END
$$;

-- migrate:down

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid) FROM cron.job WHERE jobname = 'events-outbox-prune';
    END IF;
END
$$;
DROP TRIGGER IF EXISTS messages_emit_event ON mail.messages;
DROP FUNCTION IF EXISTS public.service_webhook_result(uuid, boolean, integer, text);
DROP FUNCTION IF EXISTS public.service_webhook_claim(integer);
DROP FUNCTION IF EXISTS public.kbve_webhook_test(uuid);
DROP FUNCTION IF EXISTS public.kbve_webhook_delete(uuid);
DROP FUNCTION IF EXISTS public.kbve_webhook_rotate(uuid);
DROP FUNCTION IF EXISTS public.kbve_webhook_update(uuid, text, text[], boolean);
DROP FUNCTION IF EXISTS public.kbve_webhook_list();
DROP FUNCTION IF EXISTS public.kbve_webhook_create(text, text[]);
DROP SCHEMA IF EXISTS events CASCADE;
