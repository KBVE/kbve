-- mail RPC surface, hardened form (20260912120000). service_role calls the
-- public.* functions through PostgREST; the stalwart role calls stalwart_rcpt
-- directly as Stalwart's SQL directory. All SECURITY DEFINER, owned by
-- postgres, search_path pinned, anon/authenticated revoked.

CREATE OR REPLACE FUNCTION mail.outbound_daily_cap()
RETURNS integer
LANGUAGE sql
IMMUTABLE
SET search_path TO ''
AS $$ SELECT 20 $$;

CREATE OR REPLACE FUNCTION public.stalwart_rcpt(p_address text)
RETURNS TABLE (email text, type text, description text)
LANGUAGE sql
STABLE
STRICT
SECURITY DEFINER
SET search_path = ''
AS $$
    -- The whole address is compared, never a split fragment, so
    -- 'alice@herbmail.com@evil.example' cannot resolve. The shape
    -- check mirrors profile.username's CHECK constraints
    -- (lowercase [a-z0-9_-], 3..63 chars), which with the unique
    -- index on username makes LIMIT 1 deterministic.
    SELECT lower(u.username) || '@herbmail.com' AS email,
           'individual'::text AS type,
           u.username::text AS description
      FROM profile.username AS u
     WHERE octet_length(p_address) BETWEEN 16 AND 254
       AND lower(p_address) ~ '^[a-z0-9_-]{3,63}@herbmail[.]com$'
       AND lower(p_address) = u.username || '@herbmail.com'
     LIMIT 1;
$$;

ALTER FUNCTION public.stalwart_rcpt(text) OWNER TO postgres;

REVOKE ALL ON FUNCTION public.stalwart_rcpt(text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.stalwart_rcpt(text) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_rcpt(text) TO stalwart;

CREATE OR REPLACE FUNCTION public.herbmail_outbound_prepare(
    p_user_id     uuid,
    p_to          text,
    p_subject     text,
    p_body        text,
    p_in_reply_to text DEFAULT NULL,
    p_sent_by     text DEFAULT 'session'
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '2s'
SET statement_timeout = '5s'
AS $$
DECLARE
    v_username text;
    v_to       text;
    v_from     text;
    v_subject  text;
    v_reply    text;
    v_sent_24h integer;
    v_peer     uuid;
    v_id       uuid;
BEGIN
    IF p_sent_by IS NULL OR p_sent_by NOT IN ('session', 'key') THEN
        RAISE EXCEPTION 'herbmail_outbound_prepare: sent_by must be session or key'
            USING ERRCODE = 'invalid_parameter_value';
    END IF;
    IF p_user_id IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_username');
    END IF;
    SELECT u.username INTO v_username
      FROM profile.username AS u
     WHERE u.user_id = p_user_id;
    IF v_username IS NULL OR v_username !~ '^[a-z0-9_-]{3,63}$' THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_username');
    END IF;
    v_from := v_username || '@herbmail.com';

    v_to := lower(btrim(coalesce(p_to, '')));
    IF octet_length(v_to) NOT BETWEEN 6 AND 254
       OR v_to !~ '^[a-z0-9._%+-]{1,64}@[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)+$'
    THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_recipient');
    END IF;
    IF v_to = v_from THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'self');
    END IF;
    IF p_body IS NULL OR btrim(p_body) = '' THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'empty_body');
    END IF;
    IF octet_length(p_body) > 65536 THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'too_large');
    END IF;

    v_subject := left(regexp_replace(coalesce(p_subject, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 998);
    v_reply   := nullif(btrim(coalesce(p_in_reply_to, '')), '');
    IF v_reply IS NOT NULL AND v_reply !~ '^<[^<>[:space:]]{1,250}>$' THEN
        v_reply := NULL;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended('mail.outbound:' || p_user_id::text, 0));

    -- Compared whole, never split on '@': 'x@herbmail.com@evil.example'
    -- splits to a local-looking domain.
    IF v_to ~ '^[a-z0-9_-]{3,63}@herbmail\.com$' THEN
        SELECT u.user_id INTO v_peer
          FROM profile.username AS u
         WHERE u.username || '@herbmail.com' = v_to;
    END IF;

    -- Someone who wrote first consented by writing: an outside sender only
    -- when the hook's SPF check passed, a member only when their own sent
    -- row backs the mail this user received. Otherwise only a friendship the
    -- recipient accepted opens a conversation, and no consent held here
    -- covers a stranger's mailbox.
    IF v_peer IS NULL THEN
        IF NOT EXISTS (
            SELECT 1
              FROM mail.messages AS m
             WHERE m.user_id = p_user_id
               AND m.direction = 'in'
               AND NOT m.blocked
               AND m.from_verified
               AND lower(m.from_addr) = v_to
        ) THEN
            RETURN jsonb_build_object('ok', false, 'reason', 'not_a_reply');
        END IF;
    ELSIF NOT (
        EXISTS (
            SELECT 1
              FROM mail.messages AS m
             WHERE m.user_id = p_user_id
               AND m.direction = 'in'
               AND NOT m.blocked
               AND lower(m.from_addr) = v_to
        ) AND EXISTS (
            SELECT 1
              FROM mail.messages AS m
             WHERE m.user_id = v_peer
               AND m.direction = 'out'
               AND m.to_addr = v_from
        )
    ) AND NOT profile.may_contact(p_user_id, v_peer) THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'not_a_reply');
    END IF;

    SELECT count(*) INTO v_sent_24h
      FROM mail.messages AS m
     WHERE m.user_id = p_user_id
       AND m.direction = 'out'
       AND m.status IN ('queued', 'sent')
       AND m.received_at > now() - interval '24 hours';
    IF v_sent_24h >= mail.outbound_daily_cap() THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'daily_cap',
                                  'cap', mail.outbound_daily_cap());
    END IF;

    INSERT INTO mail.messages
        (user_id, via, direction, from_addr, from_user_id, to_addr,
         subject, body, in_reply_to, status, sent_by)
    VALUES
        (p_user_id, 'smtp', 'out', v_from, p_user_id, v_to,
         v_subject, p_body, v_reply, 'queued', p_sent_by)
    RETURNING id INTO v_id;

    RETURN jsonb_build_object('ok', true, 'id', v_id, 'from', v_from, 'to', v_to);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_outbound_mark(
    p_id         uuid,
    p_status     text,
    p_message_id text DEFAULT NULL,
    p_error      text DEFAULT NULL
)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
DECLARE
    v_message_id text;
    v_error      text;
BEGIN
    IF p_id IS NULL OR p_status IS NULL OR p_status NOT IN ('sent', 'failed') THEN
        RAISE EXCEPTION 'herbmail_outbound_mark: status must be sent or failed'
            USING ERRCODE = 'invalid_parameter_value';
    END IF;
    v_message_id := nullif(btrim(coalesce(p_message_id, '')), '');
    IF v_message_id IS NOT NULL AND v_message_id !~ '^<[^<>[:space:]]{1,250}>$' THEN
        v_message_id := NULL;
    END IF;
    v_error := left(regexp_replace(coalesce(p_error, ''), '[\x01-\x1F\x7F]+', ' ', 'g'), 2000);

    UPDATE mail.messages
       SET status     = p_status,
           message_id = coalesce(v_message_id, message_id),
           sent_at    = CASE WHEN p_status = 'sent' THEN now() ELSE sent_at END,
           error      = CASE WHEN p_status = 'failed' THEN nullif(v_error, '') ELSE NULL END
     WHERE id = p_id
       AND direction = 'out'
       AND status = 'queued';
    RETURN FOUND;
END;
$$;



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
    p_headers    jsonb DEFAULT '[]'::jsonb,
    p_sender_verified boolean DEFAULT false,
    p_header_from text DEFAULT NULL,
    p_dkim_aligned boolean DEFAULT false
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '10s'
AS $$
DECLARE
    v_cap      integer := mail.ingest_recipient_cap();
    v_all      text[]  := coalesce(p_recipients, '{}');
    v_n        integer := coalesce(array_length(coalesce(p_recipients, '{}'), 1), 0);
    v_kept     text[];
    v_overflow text[]  := '{}';
    v_fresh    text[];
    v_stored   text[]  := '{}';
    v_msg_id   text;
    v_result   jsonb;
BEGIN
    IF v_n > v_cap THEN
        -- Deterministic split: the first v_cap addresses as the envelope
        -- ordered them, the rest refused, so a retry refuses the same ones.
        v_kept     := v_all[1:v_cap];
        v_overflow := v_all[v_cap + 1 : v_n];
        RAISE LOG 'mail.stalwart_ingest: capped % recipients at %', v_n, v_cap;
    ELSE
        v_kept := v_all;
    END IF;
    v_fresh := v_kept;

    v_msg_id := mail.clean_message_id(mail.header_value(
        CASE WHEN jsonb_typeof(p_headers) = 'array' THEN p_headers ELSE '[]'::jsonb END,
        'message-id'));

    IF v_msg_id IS NOT NULL AND array_length(v_kept, 1) IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('mail.stalwart_ingest:' || v_msg_id, 0));

        SELECT coalesce(array_agg(r.rcpt ORDER BY r.ord) FILTER (WHERE NOT r.stored), '{}'),
               coalesce(array_agg(r.rcpt ORDER BY r.ord) FILTER (WHERE r.stored), '{}')
          INTO v_fresh, v_stored
          FROM (
              SELECT k.rcpt, k.ord,
                     EXISTS (
                         SELECT 1
                           FROM profile.username AS u
                           JOIN mail.messages AS m
                             ON m.user_id = u.user_id
                            AND m.message_id = v_msg_id
                            AND m.direction = 'in'
                          WHERE u.username || '@herbmail.com' = lower(btrim(coalesce(k.rcpt, '')))
                     ) AS stored
                FROM unnest(v_kept) WITH ORDINALITY AS k(rcpt, ord)
          ) AS r;

        IF array_length(v_stored, 1) IS NOT NULL THEN
            RAISE LOG 'mail.stalwart_ingest: % already holds %', v_stored, v_msg_id;
        END IF;
    END IF;

    v_result := mail.ingest(p_from, v_fresh, p_subject, p_body, p_headers, p_sender_verified,
                            p_header_from, p_dkim_aligned);

    RETURN jsonb_build_object(
        'accepted', coalesce(v_result -> 'accepted', '[]'::jsonb) || to_jsonb(v_stored),
        'rejected', coalesce(v_result -> 'rejected', '[]'::jsonb) || to_jsonb(v_overflow)
    );
END;
$$;

ALTER FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) OWNER TO postgres;
ALTER FUNCTION public.herbmail_outbound_mark(uuid, text, text, text) OWNER TO postgres;
ALTER FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) OWNER TO postgres;
ALTER FUNCTION mail.outbound_daily_cap() OWNER TO postgres;

REVOKE ALL ON FUNCTION mail.outbound_daily_cap() FROM PUBLIC;
REVOKE ALL ON FUNCTION mail.outbound_daily_cap() FROM anon, authenticated;
REVOKE ALL ON SCHEMA mail FROM PUBLIC;
REVOKE ALL ON SCHEMA mail FROM anon;

REVOKE ALL ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_outbound_prepare(uuid, text, text, text, text, text) TO service_role;
REVOKE ALL ON FUNCTION public.herbmail_outbound_mark(uuid, text, text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.herbmail_outbound_mark(uuid, text, text, text) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_outbound_mark(uuid, text, text, text) TO service_role;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION public.stalwart_ingest(text, text[], text, text, jsonb, boolean, text, boolean) TO service_role;

-- Read implementations (20260912200000, moved by 20260914120000). They take
-- the owner as p_user_id, so they live in the unexposed mail schema, revoked
-- from every API role, service_role included; the only way in is the
-- public.herbmail_* wrappers at the end of this file, which derive the owner
-- from apikeys.caller(). Shown here under their current names.

CREATE OR REPLACE FUNCTION mail.inbox_list(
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
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'from_username', m.from_username,
               'sent_by',      m.sent_by,
               'has_body',     (m.body IS NOT NULL AND m.body <> '')
           ) ORDER BY m.received_at DESC, m.id DESC), '[]'::jsonb)
      FROM (
          SELECT m.*, fu.username AS from_username
            FROM mail.messages AS m
            LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
           WHERE p_user_id IS NOT NULL
             AND m.user_id = p_user_id
             AND NOT m.blocked
             AND (p_direction IS NULL OR m.direction = p_direction)
             AND ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (m.received_at, m.id) < (p_before, p_before_id)))
           ORDER BY m.received_at DESC, m.id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS m;
$$;

CREATE OR REPLACE FUNCTION mail.message_get(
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
               'from_username', fu.username,
               'sent_by',      m.sent_by
           )
      FROM mail.messages AS m
      LEFT JOIN profile.username AS fu ON fu.user_id = m.from_user_id
     WHERE p_user_id IS NOT NULL
       AND p_id IS NOT NULL
       AND m.user_id = p_user_id
       AND m.id = p_id;
$$;

CREATE OR REPLACE FUNCTION mail.mailbox_stats(p_user_id uuid)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT jsonb_build_object(
               'username', u.username,
               'address',  CASE WHEN u.username ~ '^[a-z0-9_-]{3,63}$'
                                THEN u.username || '@herbmail.com' END,
               'inbound',  (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id AND m.direction = 'in'
                               AND NOT m.blocked),
               'outbound', (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id AND m.direction = 'out'),
               'sent_24h', (SELECT count(*) FROM mail.messages AS m
                             WHERE m.user_id = p_user_id
                               AND m.direction = 'out'
                               AND m.status IN ('queued', 'sent')
                               AND m.received_at > now() - interval '24 hours'),
               'daily_cap', mail.outbound_daily_cap(),
               'retention_days', 90
           )
      FROM (SELECT p_user_id AS user_id) AS me
      LEFT JOIN profile.username AS u ON u.user_id = me.user_id
     WHERE p_user_id IS NOT NULL;
$$;

ALTER FUNCTION mail.inbox_list(uuid, integer, timestamptz, uuid, text) OWNER TO postgres;
ALTER FUNCTION mail.message_get(uuid, uuid) OWNER TO postgres;
ALTER FUNCTION mail.mailbox_stats(uuid) OWNER TO postgres;

REVOKE ALL ON FUNCTION mail.inbox_list(uuid, integer, timestamptz, uuid, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION mail.inbox_list(uuid, integer, timestamptz, uuid, text) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION mail.inbox_list(uuid, integer, timestamptz, uuid, text) TO service_role;
REVOKE ALL ON FUNCTION mail.message_get(uuid, uuid) FROM PUBLIC;
REVOKE ALL ON FUNCTION mail.message_get(uuid, uuid) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION mail.message_get(uuid, uuid) TO service_role;
REVOKE ALL ON FUNCTION mail.mailbox_stats(uuid) FROM PUBLIC;
REVOKE ALL ON FUNCTION mail.mailbox_stats(uuid) FROM anon, authenticated;
GRANT EXECUTE ON FUNCTION mail.mailbox_stats(uuid) TO service_role;

-- ===========================================
-- THREADS (mirror of 20260912210000_mail_threads)
-- ===========================================

-- One row per conversation, ordered by latest activity. Paginates on
-- (last_activity, thread_id) for the same reason the message list does: a plain
-- timestamp cursor drops rows that share a millisecond.
DROP FUNCTION IF EXISTS mail.thread_list(uuid, integer, timestamptz, uuid, text);

CREATE OR REPLACE FUNCTION mail.thread_list(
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

-- Every message in one conversation, oldest first, so the client renders it as
-- a transcript. Bodies are capped the same way herbmail_message_get caps them.
DROP FUNCTION IF EXISTS mail.thread_get(uuid, uuid, integer);

CREATE OR REPLACE FUNCTION mail.thread_get(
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
                   'from_username',  t.from_username,
                   'sent_by',        t.sent_by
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
             AND NOT m.blocked
           ORDER BY m.received_at ASC, m.id ASC
           LIMIT least(greatest(coalesce(p_limit, 100), 1), 500)
      ) AS t;
$$;

REVOKE ALL ON FUNCTION mail.thread_list(uuid, integer, timestamptz, uuid, text) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION mail.thread_get(uuid, uuid, integer) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mail.thread_list(uuid, integer, timestamptz, uuid, text) TO service_role;
GRANT EXECUTE ON FUNCTION mail.thread_get(uuid, uuid, integer) TO service_role;

-- ===========================================
-- THREADS HARDENING (mirror of 20260912220000_mail_threads_hardening)
-- ===========================================

-- 3. last_snippet was built by regexp over mail.messages.body, but inbound
--    bodies are raw MIME, so the thread list showed Content-Type headers and
--    base64 instead of the message. Decoding MIME is the API's job -- it
--    already does it for single messages -- so the function hands back a capped
--    slice of the raw body and lets the caller render it. Capped at 8KB
--    because this is a list: fifty untrimmed bodies is a payload, not a list.
DROP FUNCTION IF EXISTS mail.thread_list(uuid, integer, timestamptz, uuid, text);

CREATE OR REPLACE FUNCTION mail.thread_list(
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
                                 AND NOT m2.blocked
                               UNION
                              SELECT m3.to_addr
                                FROM mail.messages AS m3
                               WHERE m3.user_id = m.user_id
                                 AND m3.thread_id = m.thread_id
                                 AND m3.to_addr IS NOT NULL
                                 AND NOT m3.blocked
                          ) AS addrs) AS participants
                  FROM mail.messages AS m
                 WHERE p_user_id IS NOT NULL
                   AND m.user_id = p_user_id
                   AND m.thread_id IS NOT NULL
                   AND NOT m.blocked
                   AND (p_direction IS NULL OR EXISTS (
                           SELECT 1 FROM mail.messages AS d
                            WHERE d.user_id = m.user_id
                              AND d.thread_id = m.thread_id
                              AND d.direction = p_direction
                              AND NOT d.blocked))
                 GROUP BY m.user_id, m.thread_id
            ) AS g
            JOIN LATERAL (
                SELECT lm.subject, lm.direction, lm.status, lm.body,
                       lm.headers AS last_headers
                  FROM mail.messages AS lm
                 WHERE lm.user_id = g.user_id
                   AND lm.thread_id = g.thread_id
                   AND NOT lm.blocked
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

REVOKE ALL ON FUNCTION mail.thread_list(uuid, integer, timestamptz, uuid, text) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION mail.thread_list(uuid, integer, timestamptz, uuid, text) TO service_role;

-- herbmail-api verifies the JWT itself and holds a trusted user id, so it
-- calls the service_ surface rather than proxy_, which resolves auth.uid()
-- and would be null under the service key. These wrappers exist so that is
-- one round trip instead of resolving the username separately, and so the
-- API's RPC surface stays uniformly public.herbmail_*.

CREATE OR REPLACE FUNCTION mail.friend_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT profile.service_friend_list(p_user_id, p_limit, p_before, p_before_id);
$$;

CREATE OR REPLACE FUNCTION public.herbmail_friend_act(
    p_user_id  uuid,
    p_username text,
    p_action   text,
    p_accept   boolean DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_peer uuid;
BEGIN
    IF p_user_id IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'bad_request');
    END IF;
    v_peer := profile.user_id_for_username(p_username);
    IF v_peer IS NULL THEN
        RETURN jsonb_build_object('ok', false, 'reason', 'no_such_user');
    END IF;

    RETURN CASE p_action
        WHEN 'request' THEN profile.service_friend_request(p_user_id, v_peer)
        WHEN 'respond' THEN profile.service_friend_respond(p_user_id, v_peer, p_accept)
        WHEN 'remove'  THEN profile.service_friend_remove(p_user_id, v_peer)
        WHEN 'block'   THEN profile.service_block(p_user_id, v_peer)
        WHEN 'unblock' THEN profile.service_unblock(p_user_id, v_peer)
        ELSE jsonb_build_object('ok', false, 'reason', 'bad_action')
    END;
END;
$$;

ALTER FUNCTION mail.friend_list(uuid, integer, timestamptz, uuid) OWNER TO postgres;
ALTER FUNCTION public.herbmail_friend_act(uuid, text, text, boolean)         OWNER TO postgres;

REVOKE ALL ON FUNCTION mail.friend_list(uuid, integer, timestamptz, uuid) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.herbmail_friend_act(uuid, text, text, boolean)         FROM PUBLIC, anon, authenticated;

GRANT EXECUTE ON FUNCTION mail.friend_list(uuid, integer, timestamptz, uuid) TO service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_friend_act(uuid, text, text, boolean)         TO service_role;

-- ===========================================
-- READ WRAPPERS (mirror of 20260914120000_mail_reads_auth_uid and
-- 20261120010000_apikeys_schema_init)
-- ===========================================
--
-- The read implementations above take an owner, so nobody may call them
-- directly, the service key included: a leaked service key must not read
-- every mailbox. These wrappers take no owner. apikeys.caller('mail:read')
-- answers with the session's user, or the owner of the KBVE API key in the
-- x-kbve-key header (schema/apikeys). anon is granted because the key, not
-- the role, is the credential. VOLATILE because caller() may record
-- last_used_at. herbmail_friend_act keeps its service-role p_user_id form.

REVOKE ALL ON FUNCTION mail.inbox_list(uuid, integer, timestamptz, uuid, text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.message_get(uuid, uuid) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.mailbox_stats(uuid) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.thread_list(uuid, integer, timestamptz, uuid, text) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.thread_get(uuid, uuid, integer) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.friend_list(uuid, integer, timestamptz, uuid) FROM PUBLIC, anon, authenticated, service_role;

CREATE OR REPLACE FUNCTION public.herbmail_inbox_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.inbox_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_message_get(p_id uuid)
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.message_get(apikeys.caller('mail:read'), p_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_mailbox_stats()
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.mailbox_stats(apikeys.caller('mail:read'));
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL,
    p_direction text        DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.thread_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id, p_direction);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_thread_get(
    p_thread_id uuid,
    p_limit     integer DEFAULT 100
)
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.thread_get(apikeys.caller('mail:read'), p_thread_id, p_limit);
END;
$$;

CREATE OR REPLACE FUNCTION public.herbmail_friend_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.friend_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id);
END;
$$;

ALTER FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text) OWNER TO postgres;
ALTER FUNCTION public.herbmail_message_get(uuid) OWNER TO postgres;
ALTER FUNCTION public.herbmail_mailbox_stats() OWNER TO postgres;
ALTER FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text) OWNER TO postgres;
ALTER FUNCTION public.herbmail_thread_get(uuid, integer) OWNER TO postgres;
ALTER FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid) OWNER TO postgres;

REVOKE ALL ON FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text) FROM PUBLIC, service_role;
REVOKE ALL ON FUNCTION public.herbmail_message_get(uuid) FROM PUBLIC, service_role;
REVOKE ALL ON FUNCTION public.herbmail_mailbox_stats() FROM PUBLIC, service_role;
REVOKE ALL ON FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text) FROM PUBLIC, service_role;
REVOKE ALL ON FUNCTION public.herbmail_thread_get(uuid, integer) FROM PUBLIC, service_role;
REVOKE ALL ON FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid) FROM PUBLIC, service_role;

GRANT EXECUTE ON FUNCTION public.herbmail_inbox_list(integer, timestamptz, uuid, text) TO authenticated, anon;
GRANT EXECUTE ON FUNCTION public.herbmail_message_get(uuid) TO authenticated, anon;
GRANT EXECUTE ON FUNCTION public.herbmail_mailbox_stats() TO authenticated, anon;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_list(integer, timestamptz, uuid, text) TO authenticated, anon;
GRANT EXECUTE ON FUNCTION public.herbmail_thread_get(uuid, integer) TO authenticated, anon;
GRANT EXECUTE ON FUNCTION public.herbmail_friend_list(integer, timestamptz, uuid) TO authenticated, anon;

COMMENT ON FUNCTION public.herbmail_outbound_prepare(p_user_id uuid, p_to text, p_subject text, p_body text, p_in_reply_to text, p_sent_by text) IS
    'herbmail-api outbound: enforces reply-only + daily cap and inserts a queued mail.messages row. p_sent_by is ''key'' when an API key sent it, ''session'' otherwise. service_role only.';
COMMENT ON FUNCTION public.herbmail_outbound_mark(p_id uuid, p_status text, p_message_id text, p_error text) IS
    'herbmail-api outbound: records the relay result on a queued row. service_role only.';
COMMENT ON FUNCTION public.stalwart_ingest(p_from text, p_recipients text[], p_subject text, p_body text, p_headers jsonb, p_sender_verified boolean, p_header_from text, p_dkim_aligned boolean) IS
    'Stalwart MTA hook ingest. Caps how many mailboxes one call may write to at mail.ingest_recipient_cap(); addresses past the cap come back in rejected. A recipient already holding this Message-ID is accepted without a second row, so a redelivery lands once. service_role only. p_sender_verified is the hook''s own SPF result for the envelope sender; the reply-only rule trusts only verified senders. p_header_from and p_dkim_aligned feed the receive rules: an allow rule trusts the From: header only when DKIM aligns with it.';

-- ===========================================
-- RECEIVE RULES (mirror of 20261216110711_mail_receive_rules)
-- ===========================================

CREATE FUNCTION mail.blocked_list(
    p_user_id   uuid,
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
    SELECT coalesce(jsonb_agg(jsonb_build_object(
               'id',           m.id,
               'direction',    m.direction,
               'status',       m.status,
               'from_addr',    m.from_addr,
               'to_addr',      m.to_addr,
               'subject',      m.subject,
               'message_id',   m.message_id,
               'in_reply_to',  m.in_reply_to,
               'received_at',  m.received_at,
               'sent_at',      m.sent_at,
               'from_username', NULL,
               'has_body',     (m.body IS NOT NULL AND m.body <> '')
           ) ORDER BY m.received_at DESC, m.id DESC), '[]'::jsonb)
      FROM (
          SELECT m.*
            FROM mail.messages AS m
           WHERE p_user_id IS NOT NULL
             AND m.user_id = p_user_id
             AND m.blocked
             AND ((p_before IS NULL AND p_before_id IS NULL)
                  OR (p_before IS NOT NULL AND p_before_id IS NOT NULL
                      AND (m.received_at, m.id) < (p_before, p_before_id)))
           ORDER BY m.received_at DESC, m.id DESC
           LIMIT least(greatest(coalesce(p_limit, 50), 1), 200)
      ) AS m;
$$;

CREATE FUNCTION public.herbmail_blocked_list(
    p_limit     integer     DEFAULT 50,
    p_before    timestamptz DEFAULT NULL,
    p_before_id uuid        DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
SET statement_timeout = '5s'
AS $$
BEGIN
    RETURN mail.blocked_list(apikeys.caller('mail:read'), p_limit, p_before, p_before_id);
END;
$$;

-- Rules are managed by session only, as webhooks are: a key cannot widen what
-- reaches its own inbox.
CREATE FUNCTION mail.rule_json(r mail.receive_rules)
RETURNS jsonb
LANGUAGE sql
STABLE
SET search_path = ''
AS $$
    SELECT jsonb_build_object('id', r.id, 'action', r.action, 'pattern', r.pattern,
                              'created_at', r.created_at);
$$;

CREATE FUNCTION public.herbmail_receive_rule_list()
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
    RETURN coalesce((SELECT jsonb_agg(mail.rule_json(r) ORDER BY r.action, r.pattern)
                       FROM mail.receive_rules AS r WHERE r.user_id = v_uid), '[]'::jsonb);
END;
$$;

CREATE FUNCTION public.herbmail_receive_rule_set(p_action text, p_pattern text)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
SET lock_timeout = '2s'
SET statement_timeout = '5s'
AS $$
DECLARE
    v_uid     uuid := (SELECT auth.uid());
    v_pattern text := ltrim(lower(btrim(coalesce(p_pattern, ''))), '@');
    v_row     mail.receive_rules;
BEGIN
    IF v_uid IS NULL THEN
        RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '28000';
    END IF;
    IF p_action IS NULL OR p_action NOT IN ('allow', 'block') THEN
        RAISE EXCEPTION 'bad_rule_action' USING ERRCODE = '22023';
    END IF;
    IF v_pattern !~ '^([a-z0-9._+-]{1,64}@)?([a-z0-9-]{1,63}\.)+[a-z0-9-]{2,63}$' THEN
        RAISE EXCEPTION 'bad_rule_pattern' USING ERRCODE = '22023';
    END IF;
    -- A snapshot taken before the lock would miss the rules committed while waiting.
    IF current_setting('transaction_isolation') IN ('repeatable read', 'serializable') THEN
        RAISE EXCEPTION 'bad_isolation_level' USING ERRCODE = '25000';
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('mail.receive_rules:' || v_uid::text, 0));
    IF NOT EXISTS (SELECT 1 FROM mail.receive_rules WHERE user_id = v_uid AND pattern = v_pattern)
       AND (SELECT count(*) FROM mail.receive_rules WHERE user_id = v_uid) >= 500 THEN
        RAISE EXCEPTION 'too_many_rules' USING ERRCODE = '22023';
    END IF;
    INSERT INTO mail.receive_rules (user_id, action, pattern)
    VALUES (v_uid, p_action, v_pattern)
    ON CONFLICT (user_id, pattern) DO UPDATE SET action = EXCLUDED.action
    RETURNING * INTO v_row;
    RETURN mail.rule_json(v_row);
END;
$$;

CREATE FUNCTION public.herbmail_receive_rule_delete(p_id uuid)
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
    DELETE FROM mail.receive_rules WHERE id = p_id AND user_id = v_uid;
    RETURN FOUND;
END;
$$;

ALTER FUNCTION mail.blocked_list(uuid, integer, timestamptz, uuid) OWNER TO postgres;
ALTER FUNCTION public.herbmail_blocked_list(integer, timestamptz, uuid) OWNER TO postgres;
ALTER FUNCTION mail.rule_json(mail.receive_rules) OWNER TO postgres;
ALTER FUNCTION public.herbmail_receive_rule_list() OWNER TO postgres;
ALTER FUNCTION public.herbmail_receive_rule_set(text, text) OWNER TO postgres;
ALTER FUNCTION public.herbmail_receive_rule_delete(uuid) OWNER TO postgres;

REVOKE ALL ON FUNCTION mail.blocked_list(uuid, integer, timestamptz, uuid) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION mail.rule_json(mail.receive_rules) FROM PUBLIC, anon, authenticated, service_role;
REVOKE ALL ON FUNCTION public.herbmail_blocked_list(integer, timestamptz, uuid) FROM PUBLIC, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_blocked_list(integer, timestamptz, uuid) TO anon, authenticated;
REVOKE ALL ON FUNCTION public.herbmail_receive_rule_list() FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.herbmail_receive_rule_set(text, text) FROM PUBLIC, anon, service_role;
REVOKE ALL ON FUNCTION public.herbmail_receive_rule_delete(uuid) FROM PUBLIC, anon, service_role;
GRANT EXECUTE ON FUNCTION public.herbmail_receive_rule_list() TO authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_receive_rule_set(text, text) TO authenticated;
GRANT EXECUTE ON FUNCTION public.herbmail_receive_rule_delete(uuid) TO authenticated;
