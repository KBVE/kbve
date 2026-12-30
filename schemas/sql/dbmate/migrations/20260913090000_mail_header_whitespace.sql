-- migrate:up

-- 20260913050000 recovered nothing. It ran against production and left every
-- inbound message_id null, so threading stayed broken and a conversation
-- still showed one row per message.
--
-- mail.header_value ended in btrim(h ->> 1). Single-argument btrim strips
-- spaces and nothing else, and a stored header value keeps the line
-- terminator it arrived with, so the function returned '<id@host>' with a
-- trailing CRLF attached. clean_message_id anchors on '^<...>$', so every id
-- failed validation: extraction worked, validation refused all ten rows.
-- parent_message_id survived only because its References fallback matches
-- with '\s*$' and tolerated the same trailing bytes.
--
-- The fixtures for that migration wrote header values with no terminator,
-- which is not what a message looks like, so the whole thing passed against
-- data that could not occur.
--
-- Collapsing whitespace rather than trimming it also unfolds: RFC 5322 folds
-- a long header across lines with CRLF followed by space, so References in
-- particular arrives with newlines inside it, not only at the end.
CREATE OR REPLACE FUNCTION mail.header_value(p_headers jsonb, p_name text)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT btrim(regexp_replace(h.value ->> 1, '\s+', ' ', 'g'))
      FROM jsonb_array_elements(
               CASE WHEN jsonb_typeof(p_headers) = 'array'
                    THEN p_headers ELSE '[]'::jsonb END)
           WITH ORDINALITY AS h(value, ord)
     WHERE jsonb_typeof(h.value) = 'array'
       AND lower(h.value ->> 0) = lower(p_name)
     ORDER BY h.ord
     LIMIT 1;
$$;

ALTER FUNCTION mail.header_value(jsonb, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.header_value(jsonb, text) FROM PUBLIC, anon, authenticated;

-- Redo the recovery the earlier migration could not perform.
UPDATE mail.messages AS m
   SET message_id  = coalesce(m.message_id,
                              mail.clean_message_id(mail.header_value(m.headers, 'message-id'))),
       in_reply_to = coalesce(m.in_reply_to, mail.parent_message_id(m.headers))
 WHERE m.direction = 'in'
   AND (m.message_id IS NULL OR m.in_reply_to IS NULL)
   AND jsonb_typeof(m.headers) = 'array';

SET LOCAL statement_timeout = '120s';

WITH RECURSIVE walk AS (
    SELECT m.id, m.user_id, m.in_reply_to, m.id AS root_id,
           m.received_at AS root_at, ARRAY[m.id] AS path
      FROM mail.messages AS m

    UNION ALL

    SELECT w.id, w.user_id, parent.in_reply_to, parent.id,
           parent.received_at, w.path || parent.id
      FROM walk AS w
      CROSS JOIN LATERAL (
          SELECT p.id, p.in_reply_to, p.received_at
            FROM mail.messages AS p
           WHERE p.user_id = w.user_id
             AND p.message_id = w.in_reply_to
             AND NOT p.id = ANY(w.path)
           ORDER BY p.received_at ASC, p.id ASC
           LIMIT 1
      ) AS parent
     WHERE w.in_reply_to IS NOT NULL
       AND array_length(w.path, 1) < 100
),
roots AS (
    SELECT DISTINCT ON (id) id, root_id
      FROM walk
     ORDER BY id, root_at ASC, root_id ASC
)
UPDATE mail.messages AS m
   SET thread_id = roots.root_id
  FROM roots
 WHERE m.id = roots.id
   AND m.thread_id IS DISTINCT FROM roots.root_id;

-- migrate:down

CREATE OR REPLACE FUNCTION mail.header_value(p_headers jsonb, p_name text)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT btrim(h.value ->> 1)
      FROM jsonb_array_elements(
               CASE WHEN jsonb_typeof(p_headers) = 'array'
                    THEN p_headers ELSE '[]'::jsonb END)
           WITH ORDINALITY AS h(value, ord)
     WHERE jsonb_typeof(h.value) = 'array'
       AND lower(h.value ->> 0) = lower(p_name)
     ORDER BY h.ord
     LIMIT 1;
$$;

ALTER FUNCTION mail.header_value(jsonb, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.header_value(jsonb, text) FROM PUBLIC, anon, authenticated;
