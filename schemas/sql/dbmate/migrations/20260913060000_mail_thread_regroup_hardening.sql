-- migrate:up

-- Three defects in the regroup walk 20260913050000 inherited from
-- 20260912210000, found by replaying it against constructed data rather than
-- reading it. All three are reachable from headers a sender controls.
--
-- 1. Two messages in one mailbox can carry the same Message-ID, so the parent
--    join matched several rows at once and the DISTINCT ON tie-break was left
--    to the planner. The same statement over the same rows grouped a mailbox
--    three different ways across ten plan shapes.
--
-- 2. Nothing stopped the walk revisiting a message, so ids that repeat and
--    reply to themselves multiplied paths. Eight such rows in one mailbox ran
--    past a sixty second timeout, and the migration set no timeout of its own:
--    one mailbox would have hung the deploy.
--
-- 3. Depth cannot pick a root inside a cycle. Two messages replying to each
--    other each stop on the other, so each rooted on its partner and one
--    conversation became two threads -- the same symptom this whole line of
--    work set out to fix.
--
-- The walk below takes one parent per hop under the rule mail.assign_thread()
-- already applies to live inserts, refuses a revisit, and roots on the
-- earliest message it can reach. Earliest is what survives a cycle: every
-- member reaches the same set, so they agree on one root. On an ordinary
-- chain the earliest reachable message is the one that started the thread.

-- Header order decides which value wins when a header repeats, and repeated
-- headers are exactly the case that matters. jsonb_array_elements happens to
-- emit in order; WITH ORDINALITY says so.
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

-- stalwart_ingest is reached through PostgREST with the service key. CREATE OR
-- REPLACE preserved this across the last two migrations, so this restates the
-- contract rather than changing it.
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb)
    FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb)
    TO service_role;

-- Nothing indexed message_id, so both the walk below and mail.assign_thread()
-- -- which runs this same lookup on every insert -- were doing it unsupported.
-- Not unique: one message delivered to several recipients is one row each, and
-- a redelivery is a duplicate the thread walk is now built to tolerate.
CREATE INDEX IF NOT EXISTS messages_user_message_id_idx
    ON mail.messages (user_id, message_id)
 WHERE message_id IS NOT NULL;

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

-- Regrouped threads are data and are left in place; the helper and the index revert.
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

ALTER FUNCTION mail.header_value(jsonb, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.header_value(jsonb, text) FROM PUBLIC, anon, authenticated;

DROP INDEX IF EXISTS mail.messages_user_message_id_idx;
