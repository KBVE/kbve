-- events — signed webhooks for KBVE accounts (mirror of 20261120030000_events_schema_init, 20261215222543_events_mail_thread_created)
--
-- Producers write events.outbox in their own transaction and fan out one
-- delivery per matching endpoint; services/workflows claims, signs and POSTs
-- them. Plan: docs/plans/kbve-webhooks. Functions: events_rpcs.sql.

CREATE SCHEMA IF NOT EXISTS events;
REVOKE ALL ON SCHEMA events FROM PUBLIC, anon, authenticated, service_role;

CREATE TABLE IF NOT EXISTS events.endpoints (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    url         text        NOT NULL CHECK (url ~ '^https://[^/@\s]+(/\S*)?$' AND char_length(url) <= 2048),
    secret      text        NOT NULL,
    types       text[]      NOT NULL CHECK (
                                cardinality(types) > 0
                                AND types <@ ARRAY['*', 'mail.message.received', 'mail.message.sent', 'mail.message.failed', 'mail.thread.created']::text[]
                            ),
    active      boolean     NOT NULL DEFAULT true,
    failures    integer     NOT NULL DEFAULT 0,
    last_status integer,
    last_at     timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS endpoints_user_idx ON events.endpoints (user_id);

CREATE TABLE IF NOT EXISTS events.outbox (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid        NOT NULL REFERENCES auth.users (id) ON DELETE CASCADE,
    type       text        NOT NULL,
    payload    jsonb       NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS outbox_created_idx ON events.outbox (created_at);
-- Deleting an account cascades here; without this the cascade scans the outbox.
CREATE INDEX IF NOT EXISTS outbox_user_idx ON events.outbox (user_id);

CREATE TABLE IF NOT EXISTS events.deliveries (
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
CREATE INDEX IF NOT EXISTS deliveries_due_idx ON events.deliveries (next_at) WHERE status IN ('pending', 'sending');
CREATE INDEX IF NOT EXISTS deliveries_endpoint_idx ON events.deliveries (endpoint_id);

ALTER TABLE events.endpoints ENABLE ROW LEVEL SECURITY;
ALTER TABLE events.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE events.deliveries ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON events.endpoints, events.outbox, events.deliveries FROM PUBLIC, anon, authenticated, service_role;
