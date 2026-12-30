-- migrate:up

-- Inbound mail never recorded the two headers threading is built on.
-- stalwart_ingest stored the full header array but inserted neither message_id
-- nor in_reply_to, so every delivered message had both NULL, the thread walk
-- had nothing to follow, and a conversation showed one row per message.
--
-- The headers were kept, so this is recoverable for mail already delivered:
-- the same extraction runs as a backfill, and thread_id is then recomputed.

CREATE OR REPLACE FUNCTION mail.header_value(p_headers jsonb, p_name text)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT btrim(h ->> 1)
      FROM jsonb_array_elements(
               CASE WHEN jsonb_typeof(p_headers) = 'array'
                    THEN p_headers ELSE '[]'::jsonb END) AS h
     WHERE jsonb_typeof(h) = 'array'
       AND lower(h ->> 0) = lower(p_name)
     LIMIT 1;
$$;

-- A message id is only usable if it is a single bracketed token; anything else
-- would poison the join. Same shape herbmail_outbound_mark already enforces.
CREATE OR REPLACE FUNCTION mail.clean_message_id(p_value text)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT CASE
        WHEN v ~ '^<[^<>[:space:]]{1,250}>$' THEN v
        ELSE NULL
    END
    FROM (SELECT btrim(coalesce(p_value, '')) AS v) AS t;
$$;

-- In-Reply-To is the direct parent. When a client omits it but sends
-- References, the last entry there is that same parent, so it is the fallback
-- rather than a guess.
CREATE OR REPLACE FUNCTION mail.parent_message_id(p_headers jsonb)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT coalesce(
        mail.clean_message_id(mail.header_value(p_headers, 'in-reply-to')),
        mail.clean_message_id(
            (regexp_match(
                coalesce(mail.header_value(p_headers, 'references'), ''),
                '(<[^<>[:space:]]{1,250}>)\s*$'))[1])
    );
$$;

-- stalwart_ingest is SECURITY DEFINER owned by postgres and calls these, so
-- postgres must own them too. Created by the migration role they would belong
-- to supabase_admin, and revoking PUBLIC would then lock ingest out of its own
-- helpers -- which is exactly what the first run of this migration did.
ALTER FUNCTION mail.header_value(jsonb, text) OWNER TO postgres;
ALTER FUNCTION mail.clean_message_id(text) OWNER TO postgres;
ALTER FUNCTION mail.parent_message_id(jsonb) OWNER TO postgres;

REVOKE ALL ON FUNCTION mail.header_value(jsonb, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION mail.clean_message_id(text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION mail.parent_message_id(jsonb) FROM PUBLIC, anon, authenticated;

CREATE OR REPLACE FUNCTION public.stalwart_ingest(
    p_from       text,
    p_recipients text[],
    p_subject    text DEFAULT NULL,
    p_body       text DEFAULT NULL,
    p_headers    jsonb DEFAULT '[]'::jsonb
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '10s'
AS $$
DECLARE
    v_from      text := lower(btrim(coalesce(p_from, '')));
    v_rcpt      text;
    v_addr      text;
    v_user_id   uuid;
    v_from_user uuid;
    v_subject   text;
    v_headers   jsonb;
    v_spf_pass  boolean := false;
    v_msg_id    text;
    v_reply_to  text;
    v_accepted  text[] := '{}';
    v_rejected  text[] := '{}';
BEGIN
    v_headers := CASE WHEN jsonb_typeof(p_headers) = 'array' THEN p_headers ELSE '[]'::jsonb END;
    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);
    v_msg_id   := mail.clean_message_id(mail.header_value(v_headers, 'message-id'));
    v_reply_to := mail.parent_message_id(v_headers);

    SELECT bool_or(h ->> 1 ~* '(^|[[:space:];])spf=pass') INTO v_spf_pass
      FROM jsonb_array_elements(v_headers) AS h
     WHERE jsonb_typeof(h) = 'array'
       AND lower(h ->> 0) = 'authentication-results';
    IF coalesce(v_spf_pass, false) AND v_from ~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
        SELECT u.user_id INTO v_from_user
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_from;
    END IF;

    FOREACH v_rcpt IN ARRAY coalesce(p_recipients, '{}') LOOP
        v_addr := lower(btrim(coalesce(v_rcpt, '')));
        IF v_addr !~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        SELECT u.user_id INTO v_user_id
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_addr;
        IF v_user_id IS NULL THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        INSERT INTO mail.messages (user_id, via, direction, from_addr, from_user_id,
                                   subject, body, headers, message_id, in_reply_to)
        VALUES (v_user_id, 'smtp', 'in', v_from, v_from_user,
                v_subject, p_body, v_headers, v_msg_id, v_reply_to);
        v_accepted := array_append(v_accepted, v_rcpt);
    END LOOP;

    RETURN jsonb_build_object(
        'accepted', to_jsonb(v_accepted),
        'rejected', to_jsonb(v_rejected)
    );
END;
$$;

ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) OWNER TO postgres;

-- Recover the two headers for mail already delivered.
UPDATE mail.messages AS m
   SET message_id  = coalesce(m.message_id,
                              mail.clean_message_id(mail.header_value(m.headers, 'message-id'))),
       in_reply_to = coalesce(m.in_reply_to, mail.parent_message_id(m.headers))
 WHERE m.direction = 'in'
   AND (m.message_id IS NULL OR m.in_reply_to IS NULL)
   AND jsonb_typeof(m.headers) = 'array';

-- thread_id was derived from links that did not exist yet, so every affected
-- mailbox has to be regrouped. The walk is the same one the original migration
-- used and is deterministic, so rows already grouped correctly keep their root.
WITH RECURSIVE walk AS (
    SELECT m.id, m.user_id, m.id AS root_id, m.in_reply_to, 0 AS depth
      FROM mail.messages AS m

    UNION ALL

    SELECT w.id, w.user_id, parent.id AS root_id, parent.in_reply_to, w.depth + 1
      FROM walk AS w
      JOIN mail.messages AS parent
        ON parent.user_id = w.user_id
       AND parent.message_id IS NOT NULL
       AND parent.message_id = w.in_reply_to
       AND parent.id <> w.id
     WHERE w.in_reply_to IS NOT NULL
       AND w.depth < 100
),
roots AS (
    SELECT DISTINCT ON (id) id, root_id
      FROM walk
     ORDER BY id, depth DESC
)
UPDATE mail.messages AS m
   SET thread_id = roots.root_id
  FROM roots
 WHERE m.id = roots.id
   AND m.thread_id IS DISTINCT FROM roots.root_id;

-- migrate:down

-- The recovered headers and regrouped threads are data, not schema, and are
-- left in place; only the ingest behaviour is reverted.
CREATE OR REPLACE FUNCTION public.stalwart_ingest(
    p_from       text,
    p_recipients text[],
    p_subject    text DEFAULT NULL,
    p_body       text DEFAULT NULL,
    p_headers    jsonb DEFAULT '[]'::jsonb
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '10s'
AS $$
DECLARE
    v_from      text := lower(btrim(coalesce(p_from, '')));
    v_rcpt      text;
    v_addr      text;
    v_user_id   uuid;
    v_from_user uuid;
    v_subject   text;
    v_headers   jsonb;
    v_spf_pass  boolean := false;
    v_accepted  text[] := '{}';
    v_rejected  text[] := '{}';
BEGIN
    v_headers := CASE WHEN jsonb_typeof(p_headers) = 'array' THEN p_headers ELSE '[]'::jsonb END;
    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);

    SELECT bool_or(h ->> 1 ~* '(^|[[:space:];])spf=pass') INTO v_spf_pass
      FROM jsonb_array_elements(v_headers) AS h
     WHERE jsonb_typeof(h) = 'array'
       AND lower(h ->> 0) = 'authentication-results';
    IF coalesce(v_spf_pass, false) AND v_from ~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
        SELECT u.user_id INTO v_from_user
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_from;
    END IF;

    FOREACH v_rcpt IN ARRAY coalesce(p_recipients, '{}') LOOP
        v_addr := lower(btrim(coalesce(v_rcpt, '')));
        IF v_addr !~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        SELECT u.user_id INTO v_user_id
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_addr;
        IF v_user_id IS NULL THEN
            v_rejected := array_append(v_rejected, v_rcpt);
            CONTINUE;
        END IF;
        INSERT INTO mail.messages (user_id, via, direction, from_addr, from_user_id, subject, body, headers)
        VALUES (v_user_id, 'smtp', 'in', v_from, v_from_user, v_subject, p_body, v_headers);
        v_accepted := array_append(v_accepted, v_rcpt);
    END LOOP;

    RETURN jsonb_build_object(
        'accepted', to_jsonb(v_accepted),
        'rejected', to_jsonb(v_rejected)
    );
END;
$$;

ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb) OWNER TO postgres;

DROP FUNCTION IF EXISTS mail.parent_message_id(jsonb);
DROP FUNCTION IF EXISTS mail.clean_message_id(text);
DROP FUNCTION IF EXISTS mail.header_value(jsonb, text);
