-- migrate:up

-- mail.thread.created (#39): a message that starts its own thread
-- (assign_thread left thread_id = id) emits it, in either direction.
ALTER TABLE events.endpoints DROP CONSTRAINT IF EXISTS endpoints_types_check;
ALTER TABLE events.endpoints ADD CONSTRAINT endpoints_types_check CHECK (
    cardinality(types) > 0
    AND types <@ ARRAY['*', 'mail.message.received', 'mail.message.sent', 'mail.message.failed', 'mail.thread.created']::text[]
);

CREATE OR REPLACE FUNCTION events.mail_message_event()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_type    text;
    v_payload jsonb := jsonb_build_object(
        'message_id',  NEW.id,
        'thread_id',   NEW.thread_id,
        'from',        NEW.from_addr,
        'to',          NEW.to_addr,
        'subject',     NEW.subject,
        'received_at', NEW.received_at,
        'sent_at',     NEW.sent_at
    );
BEGIN
    IF TG_OP = 'INSERT' AND NEW.thread_id = NEW.id THEN
        PERFORM events.emit(NEW.user_id, 'mail.thread.created',
                            v_payload || jsonb_build_object('direction', NEW.direction));
    END IF;

    IF TG_OP = 'INSERT' AND NEW.direction = 'in' THEN
        v_type := 'mail.message.received';
    ELSIF TG_OP = 'UPDATE' AND NEW.direction = 'out'
          AND OLD.status IS DISTINCT FROM NEW.status
          AND NEW.status IN ('sent', 'failed') THEN
        v_type := 'mail.message.' || NEW.status;
    ELSE
        RETURN NULL;
    END IF;

    PERFORM events.emit(NEW.user_id, v_type, v_payload);
    RETURN NULL;
END;
$$;

ALTER FUNCTION events.mail_message_event() OWNER TO postgres;
REVOKE ALL ON FUNCTION events.mail_message_event() FROM PUBLIC, anon, authenticated, service_role;

-- migrate:down

-- In-flight mail writes finish and new ones wait, so no thread event lands after the DELETE.
LOCK TABLE mail.messages, events.endpoints IN SHARE ROW EXCLUSIVE MODE;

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

ALTER FUNCTION events.mail_message_event() OWNER TO postgres;
REVOKE ALL ON FUNCTION events.mail_message_event() FROM PUBLIC, anon, authenticated, service_role;

DELETE FROM events.outbox WHERE type = 'mail.thread.created';
-- An endpoint left with no type is switched off rather than deleted.
UPDATE events.endpoints
   SET types  = CASE WHEN cardinality(array_remove(types, 'mail.thread.created')) = 0 THEN ARRAY['*']
                     ELSE array_remove(types, 'mail.thread.created') END,
       active = active AND cardinality(array_remove(types, 'mail.thread.created')) > 0
 WHERE 'mail.thread.created' = ANY (types);

ALTER TABLE events.endpoints DROP CONSTRAINT IF EXISTS endpoints_types_check;
ALTER TABLE events.endpoints ADD CONSTRAINT endpoints_types_check CHECK (
    cardinality(types) > 0
    AND types <@ ARRAY['*', 'mail.message.received', 'mail.message.sent', 'mail.message.failed']::text[]
);
