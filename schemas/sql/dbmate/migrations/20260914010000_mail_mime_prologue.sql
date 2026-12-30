-- migrate:up

-- The MIME headers a body needs to be parseable, and nothing else.
-- stalwart_ingest stores the header array and the body separately, so the
-- Content-Type that declares the multipart boundary never reaches the body.
-- A parser handed that body cannot tell it is multipart and returns the whole
-- thing as text -- which is why every Gmail message rendered as raw MIME,
-- boundaries and part headers included.
--
-- Only these two are exposed. The rest of the array stays server-side: the
-- thread surface stopped returning headers deliberately, since
-- Authentication-Results is attacker-influenced and has no business reaching
-- a client.
CREATE OR REPLACE FUNCTION mail.mime_prologue(p_headers jsonb)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
    SELECT nullif(concat_ws(E'\r\n',
        'Content-Type: ' || nullif(btrim(coalesce(
            mail.header_value(p_headers, 'content-type'), '')), ''),
        'Content-Transfer-Encoding: ' || nullif(btrim(coalesce(
            mail.header_value(p_headers, 'content-transfer-encoding'), '')), '')
    ), '');
$$;

ALTER FUNCTION mail.mime_prologue(jsonb) OWNER TO postgres;
REVOKE ALL ON FUNCTION mail.mime_prologue(jsonb) FROM PUBLIC, anon, authenticated;

-- herbmail_message_get also stopped returning the raw header array. The thread
-- surface dropped it deliberately in 20260912220000 and this one was missed,
-- so every single-message read handed back Authentication-Results,
-- DKIM-Signature and Received -- which carries IP addresses. The API removed
-- the field without ever reading it, so nothing needed it; shipping it was the
-- defect.

CREATE OR REPLACE FUNCTION public.herbmail_message_get(
    p_user_id uuid,
    p_id      uuid
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT jsonb_build_object(
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'via',          m.via,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'body',         left(m.body, 1048576),
               'body_truncated', (length(coalesce(m.body, '')) > 1048576),
               'mime_prologue', mail.mime_prologue(m.headers),
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'error',        m.error,
               'from_username', fu.username
           )
      FROM mail.messages AS m
      LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
     WHERE p_user_id IS NOT NULL
       AND p_id IS NOT NULL
       AND m.user_id = p_user_id
       AND m.id = p_id;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_get(
    p_user_id   uuid,
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT CASE WHEN count(*) = 0 THEN NULL ELSE jsonb_build_object(
               'thread_id', p_thread_id,
               'subject',   max(t.subject) FILTER (WHERE t.rn = 1),
               'messages',  jsonb_agg(jsonb_build_object(
                   'id',             t.id,
                   'direction',      t.direction,
                   'status',         t.status,
                   'via',            t.via,
                   'from_addr',      t.from_addr,
                   'to_addr',        t.to_addr,
                   'subject',        t.subject,
                   'body',           left(t.body, 1048576),
                   'body_truncated', (length(coalesce(t.body, '')) > 1048576),
                   'mime_prologue',  mail.mime_prologue(t.headers),
                   'message_id',     t.message_id,
                   'in_reply_to',    t.in_reply_to,
                   'received_at',    t.received_at,
                   'sent_at',        t.sent_at,
                   'error',          t.error,
                   'from_username',  t.from_username
               ) ORDER BY t.received_at ASC, t.id ASC)
           ) END
      FROM (
          SELECT m.*,
                 fu.username AS from_username,
                 row_number() OVER (ORDER BY m.received_at ASC, m.id ASC) AS rn
            FROM mail.messages AS m
            LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
           WHERE p_user_id IS NOT NULL
             AND p_thread_id IS NOT NULL
             AND m.user_id = p_user_id
             AND m.thread_id = p_thread_id
           ORDER BY m.received_at ASC, m.id ASC
           LIMIT least(greatest(coalesce(p_limit, 100), 1), 500)
      ) AS t;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'thread_id',      t.thread_id,
               'subject',        t.subject,
               'participants',   t.participants,
               'message_count',  t.message_count,
               'last_activity',  t.last_activity,
               'last_direction', t.last_direction,
               'last_status',    t.last_status,
               'last_body',      left(t.last_body, 8192),
               'last_mime_prologue', mail.mime_prologue(t.last_headers),
               'has_failure',    t.has_failure
           ) ORDER BY t.last_activity DESC, t.thread_id DESC), '[]'::jsonb)
      FROM (
          SELECT g.thread_id,
                 g.last_activity,
                 g.message_count,
                 g.has_failure,
                 last_msg.subject,
                 last_msg.direction AS last_direction,
                 last_msg.status    AS last_status,
                 last_msg.body      AS last_body,
                 last_msg.last_headers,
                 g.participants
            FROM (
                SELECT m.thread_id,
                       m.user_id,
                       max(m.received_at) AS last_activity,
                       count(*)           AS message_count,
                       bool_or(m.status = 'failed') AS has_failure,
                       (SELECT coalesce(jsonb_agg(DISTINCT addr), '[]'::jsonb)
                          FROM (
                              SELECT m2.from_addr AS addr
                                FROM mail.messages AS m2
                               WHERE m2.user_id = m.user_id
                                 AND m2.thread_id = m.thread_id
                                 AND m2.from_addr IS NOT NULL
                               UNION
                              SELECT m3.to_addr
                                FROM mail.messages AS m3
                               WHERE m3.user_id = m.user_id
                                 AND m3.thread_id = m.thread_id
                                 AND m3.to_addr IS NOT NULL
                          ) AS addrs) AS participants
                  FROM mail.messages AS m
                 WHERE p_user_id IS NOT NULL
                   AND m.user_id = p_user_id
                   AND m.thread_id IS NOT NULL
                   AND (p_direction IS NULL OR EXISTS (
                           SELECT 1 FROM mail.messages AS d
                            WHERE d.user_id = m.user_id
                              AND d.thread_id = m.thread_id
                              AND d.direction = p_direction))
                 GROUP BY m.user_id, m.thread_id
            ) AS g
            JOIN LATERAL (
                SELECT lm.subject, lm.direction, lm.status, lm.body,
                       lm.headers AS last_headers
                  FROM mail.messages AS lm
                 WHERE lm.user_id = g.user_id
                   AND lm.thread_id = g.thread_id
                 ORDER BY lm.received_at DESC, lm.id DESC
                 LIMIT 1
            ) AS last_msg ON TRUE
           WHERE ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (g.last_activity, g.thread_id) < (p_before, p_before_id)))
           ORDER BY g.last_activity DESC, g.thread_id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS t;
$$;

ALTER FUNCTION public.herbmail_message_get(uuid, uuid) OWNER TO postgres;
ALTER FUNCTION public.herbmail_thread_get(uuid, uuid, integer) OWNER TO postgres;
ALTER FUNCTION public.herbmail_thread_list(uuid, integer, timestamptz, uuid, text) OWNER TO postgres;
REVOKE ALL ON FUNCTION public.herbmail_message_get(uuid, uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.herbmail_thread_get(uuid, uuid, integer) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.herbmail_thread_list(uuid, integer, timestamptz, uuid, text) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_message_get(uuid, uuid) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_get(uuid, uuid, integer) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_list(uuid, integer, timestamptz, uuid, text) TO service_role;

-- migrate:down

CREATE OR REPLACE FUNCTION public.herbmail_message_get(
    p_user_id uuid,
    p_id      uuid
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT jsonb_build_object(
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'via',          m.via,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'body',         left(m.body, 1048576),
               'body_truncated', (length(coalesce(m.body, '')) > 1048576),
               'headers',      m.headers,
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'error',        m.error,
               'from_username', fu.username
           )
      FROM mail.messages AS m
      LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
     WHERE p_user_id IS NOT NULL
       AND p_id IS NOT NULL
       AND m.user_id = p_user_id
       AND m.id = p_id;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_get(
    p_user_id   uuid,
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT CASE WHEN count(*) = 0 THEN NULL ELSE jsonb_build_object(
               'thread_id', p_thread_id,
               'subject',   max(t.subject) FILTER (WHERE t.rn = 1),
               'messages',  jsonb_agg(jsonb_build_object(
                   'id',             t.id,
                   'direction',      t.direction,
                   'status',         t.status,
                   'via',            t.via,
                   'from_addr',      t.from_addr,
                   'to_addr',        t.to_addr,
                   'subject',        t.subject,
                   'body',           left(t.body, 1048576),
                   'body_truncated', (length(coalesce(t.body, '')) > 1048576),
                   'message_id',     t.message_id,
                   'in_reply_to',    t.in_reply_to,
                   'received_at',    t.received_at,
                   'sent_at',        t.sent_at,
                   'error',          t.error,
                   'from_username',  t.from_username
               ) ORDER BY t.received_at ASC, t.id ASC)
           ) END
      FROM (
          SELECT m.*,
                 fu.username AS from_username,
                 row_number() OVER (ORDER BY m.received_at ASC, m.id ASC) AS rn
            FROM mail.messages AS m
            LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
           WHERE p_user_id IS NOT NULL
             AND p_thread_id IS NOT NULL
             AND m.user_id = p_user_id
             AND m.thread_id = p_thread_id
           ORDER BY m.received_at ASC, m.id ASC
           LIMIT least(greatest(coalesce(p_limit, 100), 1), 500)
      ) AS t;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'thread_id',      t.thread_id,
               'subject',        t.subject,
               'participants',   t.participants,
               'message_count',  t.message_count,
               'last_activity',  t.last_activity,
               'last_direction', t.last_direction,
               'last_status',    t.last_status,
               'last_body',      left(t.last_body, 8192),
               'has_failure',    t.has_failure
           ) ORDER BY t.last_activity DESC, t.thread_id DESC), '[]'::jsonb)
      FROM (
          SELECT g.thread_id,
                 g.last_activity,
                 g.message_count,
                 g.has_failure,
                 last_msg.subject,
                 last_msg.direction AS last_direction,
                 last_msg.status    AS last_status,
                 last_msg.body      AS last_body,
                 g.participants
            FROM (
                SELECT m.thread_id,
                       m.user_id,
                       max(m.received_at) AS last_activity,
                       count(*)           AS message_count,
                       bool_or(m.status = 'failed') AS has_failure,
                       (SELECT coalesce(jsonb_agg(DISTINCT addr), '[]'::jsonb)
                          FROM (
                              SELECT m2.from_addr AS addr
                                FROM mail.messages AS m2
                               WHERE m2.user_id = m.user_id
                                 AND m2.thread_id = m.thread_id
                                 AND m2.from_addr IS NOT NULL
                               UNION
                              SELECT m3.to_addr
                                FROM mail.messages AS m3
                               WHERE m3.user_id = m.user_id
                                 AND m3.thread_id = m.thread_id
                                 AND m3.to_addr IS NOT NULL
                          ) AS addrs) AS participants
                  FROM mail.messages AS m
                 WHERE p_user_id IS NOT NULL
                   AND m.user_id = p_user_id
                   AND m.thread_id IS NOT NULL
                   AND (p_direction IS NULL OR EXISTS (
                           SELECT 1 FROM mail.messages AS d
                            WHERE d.user_id = m.user_id
                              AND d.thread_id = m.thread_id
                              AND d.direction = p_direction))
                 GROUP BY m.user_id, m.thread_id
            ) AS g
            JOIN LATERAL (
                SELECT lm.subject, lm.direction, lm.status, lm.body
                  FROM mail.messages AS lm
                 WHERE lm.user_id = g.user_id
                   AND lm.thread_id = g.thread_id
                 ORDER BY lm.received_at DESC, lm.id DESC
                 LIMIT 1
            ) AS last_msg ON TRUE
           WHERE ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (g.last_activity, g.thread_id) < (p_before, p_before_id)))
           ORDER BY g.last_activity DESC, g.thread_id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS t;
$$;

DROP FUNCTION IF EXISTS mail.mime_prologue(jsonb);
